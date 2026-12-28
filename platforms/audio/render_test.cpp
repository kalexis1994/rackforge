#include "packet_writer.h"
#include <cstdio>
#include <limits>
using rackforge::PacketWriter;
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "Failed at line %d: %s\n", __LINE__, #x); return 1; } } while (0)

struct Signal {
    float left[64], right[64];
    int frame = 0;
    static void next(void* ctx, const float** channels, bool) {
        auto& s = *static_cast<Signal*>(ctx);
        for (int i = 0; i < 64; ++i) {
            s.left[i] = ++s.frame / 1024.f;
            s.right[i] = -s.left[i];
        }
        channels[0] = s.left;
        channels[1] = s.right;
    }
};

int main() {
    Signal signal{};
    PacketWriter out;
    out.render = Signal::next;
    out.context = &signal;
    out.offset = out.block = 64;
    int frame = 0;
    for (uint32_t packet : {144, 144, 17, 1, 255}) {
        float output[255][8];
        memset(output, 0xff, sizeof output);
        out.interleave(reinterpret_cast<uint8_t*>(output), packet, {8,32,32,true});
        for (uint32_t i = 0; i < packet; ++i) {
            CHECK(output[i][0] == ++frame / 1024.f);
            CHECK(output[i][1] == -output[i][0]);
            for (int c = 2; c < 8; ++c) CHECK(output[i][c] == 0);
        }
    }
    uint32_t pcm = 0;
    auto ptr = reinterpret_cast<uint8_t*>(&pcm);
    PacketWriter::encode(ptr, -2.f, 16, 16, false);
    CHECK(pcm == 0x8000);
    PacketWriter::encode(ptr, 1.f, 24, 24, false);
    CHECK(pcm == 0x7fffff);
    PacketWriter::encode(ptr, 1.f, 32, 24, false);
    CHECK(pcm == 0x7fffff00);
    PacketWriter::encode(ptr, -1.f, 32, 32, false);
    CHECK(pcm == 0x80000000);
    PacketWriter::encode(ptr, std::numeric_limits<float>::quiet_NaN(), 32, 32, true);
    CHECK(pcm == 0);
    return 0;
}
