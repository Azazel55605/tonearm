#include <jni.h>
#include <oboe/Oboe.h>

#include <algorithm>
#include <memory>

// Only the engine thread owns or uses the handle. Diagnostics reads a published snapshot.
using Stream = std::shared_ptr<oboe::AudioStream>;
static oboe::AudioStream& stream(jlong handle) { return **reinterpret_cast<Stream*>(handle); }

static void check(JNIEnv* env, oboe::Result result) {
    if (result != oboe::Result::OK) {
        env->ThrowNew(env->FindClass("java/lang/IllegalStateException"), oboe::convertToText(result));
    }
}

#define NATIVE(name) Java_io_github_azazel55605_tonearm_AAudioNative_##name

extern "C" JNIEXPORT jlong JNICALL NATIVE(open)(JNIEnv* env, jobject, jint device, jint rate, jint channels,
                                                jint format, jboolean exclusive) {
    oboe::AudioStreamBuilder builder;
    builder.setAudioApi(oboe::AudioApi::AAudio)
        ->setDirection(oboe::Direction::Output)
        ->setUsage(oboe::Usage::Media)
        ->setContentType(oboe::ContentType::Music)
        ->setDeviceId(device)
        ->setChannelCount(channels)
        ->setSampleRate(rate)
        ->setFormat(static_cast<oboe::AudioFormat>(format))
        ->setSharingMode(exclusive ? oboe::SharingMode::Exclusive : oboe::SharingMode::Shared)
        ->setPerformanceMode(exclusive ? oboe::PerformanceMode::LowLatency : oboe::PerformanceMode::None)
        ->setBufferCapacityInFrames(rate * 2 / 5);
    Stream out;
    auto result = builder.openStream(out);
    if (result != oboe::Result::OK && exclusive) {
        builder.setSharingMode(oboe::SharingMode::Shared)->setPerformanceMode(oboe::PerformanceMode::None);
        result = builder.openStream(out);
    }
    if (result != oboe::Result::OK) {
        env->ThrowNew(env->FindClass("java/lang/UnsupportedOperationException"), oboe::convertToText(result));
        return 0;
    }
    if (out->getAudioApi() != oboe::AudioApi::AAudio || out->getSampleRate() != rate ||
        out->getChannelCount() != channels || static_cast<int>(out->getFormat()) != format) {
        out->close();
        return 0;
    }
    out->setBufferSizeInFrames(std::min(out->getBufferCapacityInFrames(), rate * 2 / 5));
    return reinterpret_cast<jlong>(new Stream(std::move(out)));
}

extern "C" JNIEXPORT jint JNICALL NATIVE(write)(JNIEnv* env, jobject, jlong handle, jobject buffer,
                                                jint offset, jint size) {
    auto& out = stream(handle);
    const auto frame = out.getBytesPerFrame();
    auto* data = static_cast<uint8_t*>(env->GetDirectBufferAddress(buffer));
    if (!data || offset < 0 || size < 0 || jlong(offset) + size > env->GetDirectBufferCapacity(buffer) ||
        frame <= 0 || size % frame != 0) {
        env->ThrowNew(env->FindClass("java/lang/IllegalArgumentException"), "Invalid PCM buffer");
        return 0;
    }
    const auto result = out.write(data + offset, size / frame, 1000000000L);
    if (!result) {
        check(env, result.error());
        return 0;
    }
    return result.value() * frame;
}

extern "C" JNIEXPORT void JNICALL NATIVE(start)(JNIEnv* env, jobject, jlong handle) {
    check(env, stream(handle).start());
}
extern "C" JNIEXPORT void JNICALL NATIVE(pause)(JNIEnv* env, jobject, jlong handle) {
    check(env, stream(handle).pause());
}
extern "C" JNIEXPORT void JNICALL NATIVE(flush)(JNIEnv* env, jobject, jlong handle) {
    check(env, stream(handle).flush());
}
extern "C" JNIEXPORT void JNICALL NATIVE(close)(JNIEnv*, jobject, jlong handle) {
    std::unique_ptr<Stream> owner(reinterpret_cast<Stream*>(handle));
    (*owner)->close();
}

extern "C" JNIEXPORT void JNICALL NATIVE(readStats)(JNIEnv* env, jobject, jlong handle, jlongArray array) {
    auto& out = stream(handle);
    const auto xruns = out.getXRunCount();
    const jlong values[] = {out.getDeviceId(),
                            out.getFramesRead(),
                            out.getBufferSizeInFrames(),
                            out.getBufferCapacityInFrames(),
                            xruns ? xruns.value() : -1,
                            out.getSharingMode() == oboe::SharingMode::Exclusive,
                            out.getHardwareSampleRate(),
                            static_cast<int>(out.getHardwareFormat()),
                            out.getHardwareChannelCount(),
                            out.getFramesPerBurst()};
    env->SetLongArrayRegion(array, 0, sizeof(values) / sizeof(values[0]), values);
}

extern "C" JNIEXPORT jlong JNICALL NATIVE(framesRead)(JNIEnv*, jobject, jlong handle) {
    return stream(handle).getFramesRead();
}
