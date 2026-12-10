#include "usb_clock.h"
#include <array>
#include <cerrno>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <cstring>
#include <jni.h>
#include <linux/usbdevice_fs.h>
#include <memory>
#include <mutex>
#include <poll.h>
#include <sys/ioctl.h>
#include <sys/resource.h>
#include <thread>
#include <unistd.h>
#include <vector>

namespace {
using namespace std::chrono_literals;
// Buffers remain at fixed addresses from SUBMITURB until REAPURB or teardown.
struct Transfer {
    std::unique_ptr<usbdevfs_urb, decltype(&std::free)> urb{nullptr, &std::free};
    std::vector<uint8_t> data;
    int frames = 0;
    bool pending = false;
    void init(int ep, int packets, int maxPacket) {
        urb.reset(static_cast<usbdevfs_urb *>(
            std::calloc(1, sizeof(usbdevfs_urb) + packets * sizeof(usbdevfs_iso_packet_desc))));
        if (!urb)
            throw std::bad_alloc();
        data.resize(packets * maxPacket);
        urb->type = USBDEVFS_URB_TYPE_ISO;
        urb->endpoint = ep;
        urb->flags = USBDEVFS_URB_ISO_ASAP;
        urb->number_of_packets = packets;
        urb->buffer = data.data();
        urb->usercontext = this;
    }
};

class UsbStream {
  public:
    UsbStream(int device, int hz, int ch, int width, int precision, bool highSpeed, int ep, int max,
              int interval, int fb, int feedbackSize)
        : fd(device), rate(hz), frame(ch * width), width(width), bits(precision), packetMax(max),
          clock(rate, highSpeed, interval), feedbackSize(feedbackSize), ring((rate * 2 / 5) * frame) {
        // About 4 ms per URB, with up to 8 transfers scheduled ahead.
        const int packets = std::clamp(clock.ticks / (250 * clock.period), 1, 32);
        for (auto &t : out)
            t.init(ep, packets, max);
        if (fb)
            for (auto &t : feedback)
                t.init(fb, 1, feedbackSize);
        worker = std::thread([this] { run(); });
    }
    ~UsbStream() {
        {
            std::lock_guard lock(mutex);
            closing = true;
            cv.notify_all();
        }
        worker.join();
    }
    void start() {
        std::lock_guard lock(mutex);
        enabled = true;
        cv.notify_all();
    }
    int pause() {
        std::unique_lock lock(mutex);
        enabled = false;
        cv.notify_all();
        if (!cv.wait_for(lock, 1500ms, [this] { return !inFlight() || error; }))
            return ETIMEDOUT;
        return error;
    }
    void flush() {
        std::lock_guard lock(mutex);
        used = readAt = 0;
        started = false;
        starving = false; // head is monotonic across flush
    }
    int write(const uint8_t *source, int bytes) {
        std::unique_lock lock(mutex);
        if (!cv.wait_for(lock, 2s, [this] { return error || closing || used < ring.size(); }))
            return -ETIMEDOUT;
        if (error || closing)
            return -(error ? error : ENODEV);
        int n = static_cast<int>(std::min<size_t>(bytes, ring.size() - used));
        size_t pos = (readAt + used) % ring.size();
        size_t first = std::min<size_t>(n, ring.size() - pos);
        std::memcpy(&ring[pos], source, first);
        std::memcpy(ring.data(), source + first, n - first);
        used += n;
        cv.notify_all();
        return n;
    }
    void setGain(double value) {
        std::lock_guard lock(mutex);
        gain = std::clamp(value, 0.0, 1.0);
    }
    int stats(jlong *s) {
        std::lock_guard lock(mutex);
        s[0] = played;
        s[1] = underruns;
        s[2] = ring.size() / frame + scheduledCapacity();
        return error;
    }

  private:
    int fd, rate, frame, width, bits, packetMax;
    UsbPacketClock clock;
    int feedbackSize;
    std::vector<uint8_t> ring;
    size_t readAt = 0, used = 0;
    std::array<Transfer, 8> out;
    std::array<Transfer, 2> feedback;
    int error = 0, underruns = 0;
    jlong played = 0;
    bool enabled = false, started = false, starving = false, closing = false;
    double gain = 0;
    std::mutex mutex;
    std::condition_variable cv;
    std::thread worker;

    int scheduledCapacity() const {
        return static_cast<int>(out.size()) * out[0].urb->number_of_packets * packetMax / frame;
    }
    bool inFlight() const {
        return std::any_of(out.begin(), out.end(), [](auto &t) { return t.pending; }) ||
               std::any_of(feedback.begin(), feedback.end(), [](auto &t) { return t.pending; });
    }
    void submit(Transfer &t, int size) {
        t.urb->buffer_length = size;
        if (ioctl(fd, USBDEVFS_SUBMITURB, t.urb.get()) == 0)
            t.pending = true;
        else
            error = errno;
    }
    void submitOutput(Transfer &t) {
        int bytes = 0;
        for (int p = 0; p < t.urb->number_of_packets; ++p) {
            // The feedback can ask for one extra frame when the descriptor has no headroom.
            const int length = std::min(clock.next(), packetMax / frame) * frame;
            t.urb->iso_frame_desc[p].length = length;
            bytes += length;
        }
        const int real = static_cast<int>(std::min<size_t>(used, bytes));
        const int first = static_cast<int>(std::min<size_t>(real, ring.size() - readAt));
        std::memcpy(t.data.data(), &ring[readAt], first);
        std::memcpy(t.data.data() + first, ring.data(), real - first);
        usbGain(t.data.data(), real, width, bits, gain);
        std::fill(t.data.begin() + real, t.data.begin() + bytes, 0);
        readAt = (readAt + real) % ring.size();
        used -= real;
        t.frames = real / frame;
        submit(t, bytes);
    }
    void reap(bool cancelling) {
        usbdevfs_urb *urb = nullptr;
        while (ioctl(fd, USBDEVFS_REAPURBNDELAY, &urb) == 0) {
            auto *t = static_cast<Transfer *>(urb->usercontext);
            t->pending = false;
            if (cancelling)
                continue;
            if (urb->status != 0) {
                error = -urb->status;
                return;
            }
            if (urb->endpoint & 0x80) {
                auto p = urb->iso_frame_desc[0];
                if (!p.status && p.actual_length <= static_cast<unsigned>(feedbackSize))
                    clock.feedback(t->data.data(), static_cast<int>(p.actual_length));
            } else {
                for (int p = 0; p < urb->number_of_packets; ++p) {
                    if (urb->iso_frame_desc[p].status != 0) {
                        error = EIO;
                        return;
                    }
                }
                played += t->frames;
            }
        }
        if (errno != EAGAIN && errno != EINTR)
            error = errno;
    }
    void waitUsb(std::unique_lock<std::mutex> &lock) {
        lock.unlock();
        pollfd event{fd, POLLOUT, 0};
        poll(&event, 1, 5);
        lock.lock();
    }
    void run() {
        setpriority(PRIO_PROCESS, 0, -12);
        std::unique_lock lock(mutex);
        while (!closing && !error) {
            if (inFlight())
                reap(false);
            if (enabled && !error) {
                if (!started && used) {
                    cv.wait_for(lock, 15ms,
                                [this] { return closing || !enabled || used >= size_t(rate / 25 * frame); });
                    if (closing || !enabled)
                        continue;
                    started = true;
                }
                if (started) {
                    for (auto &t : feedback)
                        if (t.urb && !t.pending && !error) {
                            t.urb->iso_frame_desc[0].length = feedbackSize;
                            submit(t, feedbackSize);
                        }
                    if (used && std::none_of(out.begin(), out.end(), [](auto &t) { return t.pending; }) &&
                        starving)
                        ++underruns;
                    if (used)
                        starving = false;
                    for (auto &t : out)
                        if (!t.pending && used && !error)
                            submitOutput(t);
                    if (!used && std::none_of(out.begin(), out.end(), [](auto &t) { return t.pending; }))
                        starving = true;
                }
            }
            cv.notify_all();
            if (error || closing)
                break;
            if (inFlight())
                waitUsb(lock);
            else
                cv.wait(lock, [this] { return closing || (enabled && used); });
        }
        // Cancel only transfers belonging to this authorized DAC connection.
        for (auto &t : out)
            if (t.pending)
                ioctl(fd, USBDEVFS_DISCARDURB, t.urb.get());
        for (auto &t : feedback)
            if (t.pending)
                ioctl(fd, USBDEVFS_DISCARDURB, t.urb.get());
        auto deadline = std::chrono::steady_clock::now() + 500ms;
        while (inFlight() && std::chrono::steady_clock::now() < deadline) {
            reap(true);
            if (error == ENODEV)
                break;
            if (inFlight())
                waitUsb(lock);
        }
        cv.notify_all();
    }
};
UsbStream *get(jlong h) {
    return reinterpret_cast<UsbStream *>(h);
}
void fail(JNIEnv *env, int err) {
    env->ThrowNew(env->FindClass("java/lang/IllegalStateException"), std::strerror(err));
}
} // namespace
#define USB(name) Java_io_github_azazel55605_tonearm_UsbIso_##name
extern "C" JNIEXPORT jint JNICALL USB(speed)(JNIEnv *, jobject, jint fd) {
    return ioctl(fd, USBDEVFS_GET_SPEED);
}
extern "C" JNIEXPORT jlong JNICALL USB(open)(JNIEnv *env, jobject, jint fd, jint rate, jint channels,
                                             jint width, jint bits, jboolean high, jint ep, jint max,
                                             jint interval, jint fb, jint fbSize) {
    if (fd < 0 || rate < 8000 || rate > 768000 || channels < 1 || channels > 32 || width < 2 || width > 4 ||
        bits < 1 || bits > width * 8 || max < 1 || max > 3072 || interval < 1 || interval > 8 || ep < 1 ||
        ep > 15 || (fb && (fb < 129 || fb > 143 || fbSize < 3 || fbSize > 4))) {
        fail(env, EINVAL);
        return 0;
    }
    try {
        return reinterpret_cast<jlong>(
            new UsbStream(fd, rate, channels, width, bits, high, ep, max, interval, fb, fbSize));
    } catch (const std::exception &e) {
        env->ThrowNew(env->FindClass("java/lang/IllegalStateException"), e.what());
        return 0;
    }
}
extern "C" JNIEXPORT jint JNICALL USB(write)(JNIEnv *env, jobject, jlong h, jobject buffer, jint offset,
                                             jint size) {
    auto *p = static_cast<uint8_t *>(env->GetDirectBufferAddress(buffer));
    if (!p || offset < 0 || size <= 0 || jlong(offset) + size > env->GetDirectBufferCapacity(buffer)) {
        fail(env, EINVAL);
        return 0;
    }
    int n = get(h)->write(p + offset, size);
    if (n < 0)
        fail(env, -n);
    return n;
}
extern "C" JNIEXPORT void JNICALL USB(stats)(JNIEnv *env, jobject, jlong h, jlongArray a) {
    jlong s[3];
    int err = get(h)->stats(s);
    if (err)
        fail(env, err);
    else
        env->SetLongArrayRegion(a, 0, 3, s);
}
extern "C" JNIEXPORT void JNICALL USB(start)(JNIEnv *, jobject, jlong h) {
    get(h)->start();
}
extern "C" JNIEXPORT void JNICALL USB(pause)(JNIEnv *env, jobject, jlong h) {
    int err = get(h)->pause();
    if (err)
        fail(env, err);
}
extern "C" JNIEXPORT void JNICALL USB(flush)(JNIEnv *, jobject, jlong h) {
    get(h)->flush();
}
extern "C" JNIEXPORT void JNICALL USB(gain)(JNIEnv *, jobject, jlong h, jdouble v) {
    get(h)->setGain(v);
}
extern "C" JNIEXPORT void JNICALL USB(close)(JNIEnv *, jobject, jlong h) {
    delete get(h);
}
