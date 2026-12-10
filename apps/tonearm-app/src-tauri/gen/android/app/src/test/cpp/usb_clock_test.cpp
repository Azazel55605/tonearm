#include "../../main/cpp/usb_clock.h"
#include <array>
#include <cassert>
#include <vector>

int main() {
    for (int rate : {44100, 48000, 88200, 96000, 176400, 192000, 384000}) {
        for (bool high : {false, true})
            for (int interval : {1, 2, 4}) {
                UsbPacketClock clock(rate, high, interval);
                int total = 0;
                for (int n = 0; n < clock.ticks / clock.period; ++n)
                    total += clock.next();
                assert(total == rate);
            }
    }
    UsbPacketClock clock(384000, true, 1);
    // 48.125 PCM frames per microframe in 16.16. Verify closed-loop pacing and reject bad feedback.
    std::array<uint8_t, 4> reported{0, 32, 48, 0};
    clock.feedback(reported.data(), 4);
    int total = 0;
    for (int i = 0; i < 8000; ++i)
        total += clock.next();
    assert(total == 385000);
    reported.fill(0);
    clock.feedback(reported.data(), 4);
    assert(clock.next() == 48);
    UsbPacketClock full(48000, false, 1);
    uint8_t fb10_14[] = {0, 0x20, 0x0c}; // 48.5 samples/ms
    full.feedback(fb10_14, 3);
    assert(full.next() + full.next() == 97);
    // Unity copies every source bit. Check signed scaling and padding in 24-in-32.
    for (int bytes : {2, 3, 4}) {
        std::vector<uint8_t> data(2 * bytes, 0xff);
        auto original = data;
        usbGain(data.data(), data.size(), bytes, 8 * bytes, 1.0);
        assert(data == original);
        usbGain(data.data(), data.size(), bytes, 8 * bytes, 0);
        assert(std::all_of(data.begin(), data.end(), [](auto n) { return n == 0; }));
    }
    std::array<uint8_t, 8> data{0, 0, 0, 0x80, 0, 0xff, 0xff, 0x7f};
    usbGain(data.data(), data.size(), 4, 24, 0.5);
    assert((data == std::array<uint8_t, 8>{0, 0, 0, 0xc0, 0, 0xff, 0xff, 0x3f}));
}
