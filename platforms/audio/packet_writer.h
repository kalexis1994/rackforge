#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>

namespace rackforge {
// Stereo planar blocks to interleaved, little-endian device packets.
// No allocations. The source remains valid until the next render call.
struct PacketWriter {
    using Render = void (*)(void*, const float**, bool);
    Render render = nullptr;
    void* context = nullptr;
    const float* source[2]{};
    uint32_t block = 0, offset = 0;
    bool missedDeadline = false;
    struct Format { uint16_t channels, bits, valid; bool floating; };
    static void encode(uint8_t* dst, float value, uint16_t bits, uint16_t valid, bool floating) {
        if (!std::isfinite(value)) value = 0;
        if (floating) { memcpy(dst, &value, sizeof value); return; }
        double scale = double(1ULL << (valid - 1));
        auto sample = static_cast<int32_t>(std::clamp(double(value) * scale, -scale, scale - 1));
        uint32_t packed = uint32_t(sample) << (bits - valid);
        memcpy(dst, &packed, bits / 8);
    }
    // Keep a cursor inside the current source buffer when the endpoint
    // packet ends between source block boundaries.
    void interleave(uint8_t* dest, uint32_t count, Format f) {
        const auto stride = f.channels * (f.bits / 8);
        if (f.channels > 2) memset(dest, 0, size_t(count) * stride);
        while (count) {
            if (offset == block) {
                render(context, source, missedDeadline);
                missedDeadline = false;
                offset = 0;
            }
            uint32_t n = std::min<uint32_t>(count, block - offset);
            for (uint32_t i = 0; i < n; ++i) {
                for (int ch = 0; ch < 2; ++ch)
                    encode(dest + ch * (f.bits / 8), source[ch] ? source[ch][offset+i] : 0,
                           f.bits, f.valid, f.floating);
                dest += stride;
            }
            offset += n;
            count -= n;
        }
    }
};
} // namespace rackforge
