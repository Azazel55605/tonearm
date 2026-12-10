#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>

// USB Audio rates are expressed per 1 ms frame (full speed) or 125 us microframe
// (high speed). Keep the fractional remainder across both packets and transfers.
class UsbPacketClock {
  public:
    UsbPacketClock(int rate, bool highSpeed, int interval)
        : ticks(highSpeed ? 8000 : 1000), period(1 << (interval - 1)), nominal(uint64_t(rate) << 16),
          increment(nominal) {}
    int next() {
        phase += increment * period;
        const uint64_t denominator = uint64_t(ticks) << 16;
        const int frames = static_cast<int>(phase / denominator);
        phase %= denominator;
        return frames;
    }
    void feedback(const uint8_t *data, int length) {
        if (length != 3 && length != 4)
            return;
        uint64_t raw = data[0] | (uint64_t(data[1]) << 8) | (uint64_t(data[2]) << 16);
        if (length == 4)
            raw |= uint64_t(data[3]) << 24;
        uint64_t value = (raw << (length == 3 ? 2 : 0)) * ticks;
        if (length == 3 && ticks == 8000)
            value /= 8;
        // Some high-speed DACs report samples per millisecond in a 16.16 word.
        if (ticks == 8000 && value > nominal * 7)
            value /= 8;
        if (value >= nominal * 98 / 100 && value <= nominal * 102 / 100)
            increment = value;
    }
    const int ticks, period;

  private:
    uint64_t nominal, increment, phase = 0;
};

// USB integer PCM is little-endian and left-justified when the subslot is wider than its precision.
inline void usbGain(uint8_t *data, size_t size, int width, int bits, double gain) {
    if (gain >= 1.0)
        return;
    if (gain <= 0.0) {
        std::fill_n(data, size, uint8_t(0));
        return;
    }
    const int shift = 32 - bits;
    for (size_t i = 0; i < size; i += width) {
        uint32_t word = 0;
        for (int j = 0; j < width; ++j)
            word |= uint32_t(data[i + j]) << (8 * j);
        int32_t sample = static_cast<int32_t>(word << (32 - width * 8)) >> shift;
        word = (static_cast<uint32_t>(int32_t(double(sample) * gain)) << (width * 8 - bits));
        for (int j = 0; j < width; ++j)
            data[i + j] = static_cast<uint8_t>(word >> (8 * j));
    }
}
