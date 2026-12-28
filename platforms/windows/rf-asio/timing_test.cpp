#include "timing.h"
#include "wave_rt.h"

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "failed: %s\n", #test); return 1; } } while (0)

int main() {
    // Model the 64-frame, 32-bit stereo WaveRT double buffer in ordinary RAM.
    BYTE ring[1024]{};
    ULONG cursor = 0;
    KernelStream ks;
    ks.position = &cursor;
    ks.half = sizeof(ring) / 2;
    ks.buffer.ActualBufferSize = sizeof ring;
    ks.buffer.BufferAddress = ring;
    BYTE* dest = nullptr;
    CHECK(ks.writable(dest) == S_OK && dest == ring + 512);
    cursor = 511;
    CHECK(ks.writable(dest) == S_FALSE);
    cursor = 512;
    CHECK(ks.writable(dest) == S_OK && dest == ring);
    cursor = 0;
    CHECK(ks.writable(dest) == S_OK && dest == ring + 512);
    ks.close();
    CHECK(!ks.position);

    StreamTiming t{};
    t.frequency = 1000;
    t.host = 6;
    t.record(100, 102, 110, 10, false);
    CHECK(t.startup.maxHost == 6 && t.startup.maxPosition == 2 && t.startup.maxDelivery == 2);
    CHECK(t.host == 0 && !t.startup.slow);
    t.record(3100, 3101, 3101, 10, true);
    t.record(3110, 3111, 3121, 10, false);
    CHECK(t.live.packets == 2 && t.live.duplicates == 1);
    CHECK(t.live.slow == 1 && t.live.late == 1);
}
