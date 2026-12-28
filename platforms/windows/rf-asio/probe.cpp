#include "api.h"
#include "devices.h"
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {
ASIOBufferInfo buffers[2]{};
long frames, blocks, errors, losses;
unsigned long long last, worst;
IASIO* driver;
unsigned long histogram[20001]{};
long percentile(long percent) {
    long remaining = ((blocks - 1) * percent + 99) / 100;
    for (long us = 0; us <= 20000; ++us) {
        remaining -= histogram[us];
        if (remaining <= 0) return us;
    }
    return 20000;
}
void render(long index, ASIOBool direct) {
    if (index != (blocks & 1) || !direct) ++errors;
    for (auto& b : buffers)
        std::fill_n(static_cast<float*>(b.buffers[index]), frames, 0.0f);
    driver->outputReady();
    ++blocks;
}
ASIOTime* timed(ASIOTime* time, long index, ASIOBool direct) {
    auto& info = time->timeInfo;
    auto p = info.samplePosition;
    auto t = info.systemTime;
    unsigned long long now = (1ULL * t.hi << 32) | t.lo;
    if (p.hi || p.lo != ULONG(blocks * frames) || now < last) ++errors;
    if (last) {
        worst = std::max(worst, now - last);
        ++histogram[std::min(20000ULL, (now - last + 500) / 1000)];
    }
    last = now;
    render(index, direct);
    return time;
}
long message(long selector, long value, void*, double*) {
    if (selector == kAsioOverload) ++losses;
    return selector == kAsioSupportsTimeInfo ||
           (selector == kAsioSelectorSupported && value == kAsioOverload);
}
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr, "Failed: %s\n", #expr); return 1; } } while(0)

int test(long size, double rate, long ms) {
    frames = size;
    blocks = errors = losses = 0;
    last = worst = 0;
    buffers[1].channelNum = 1;
    ASIOCallbacks cb{render, nullptr, message, timed};
    CHECK(driver->setSampleRate(rate) == ASE_OK);
    CHECK(driver->createBuffers(buffers, 2, 31, &cb) == ASE_InvalidParameter);
    CHECK(driver->createBuffers(buffers, 2, size, &cb) == ASE_OK);
    CHECK(driver->createBuffers(buffers, 2, size, &cb) == ASE_InvalidMode);
    long in, out;
    CHECK(driver->getLatencies(&in, &out) == ASE_OK);
    Metrics m{};
    KsMetrics ks{};
    if (driver->future(rfKsMetrics, &ks) == ASE_SUCCESS) {
        printf("KS %s period %ld frames, queue %ld frames, FIFO contribution %ld frames\n",
               ks.waveRT ? "WaveRT" : "WaveCyclic", ks.periodFrames, ks.queueFrames, ks.fifoFrames);
    } else if (driver->future(rfMetrics, &m) == ASE_SUCCESS) {
        printf("device min %.3f ms, period %ld, capacity %ld, GetStreamLatency %.3f ms\n",
               m.minimum100ns / 10000., m.periodFrames, m.capacityFrames, m.stream100ns / 10000.);
    }
    CHECK(driver->start() == ASE_OK);
    Sleep(ms);
    CHECK(driver->stop() == ASE_OK);
    CHECK(driver->disposeBuffers() == ASE_OK);
    printf("%.0f Hz %ld frames: reported %ld frames (%.3f ms), %ld callbacks, "
           "p99 gap %.3f ms, max gap %.3f ms, %ld overloads, %ld timing/index errors\n",
           rate, size, out, out * 1000.0 / rate, blocks, percentile(99) / 1000., worst / 1e6, losses, errors);
    CHECK(blocks >= 2 && blocks * double(size) >= rate * ms / 1000 * 0.95 && !errors && !losses);
    return 0;
}
}
int main(int argc, char** argv) {
    if (argc != 2 && argc != 5) {
        fprintf(stderr, "Usage: rf-probe DLL [frames rate duration_ms]\n");
        return 2;
    }
    CHECK(SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED)));
    if (!strcmp(argv[1], "--list")) {
        CHECK(SUCCEEDED(listDevices()));
        CoUninitialize();
        return 0;
    }
    auto dll = LoadLibraryA(argv[1]);
    CHECK(dll);
    auto get = reinterpret_cast<decltype(&DllGetClassObject)>(GetProcAddress(dll,"DllGetClassObject"));
    auto unload = reinterpret_cast<decltype(&DllCanUnloadNow)>(GetProcAddress(dll,"DllCanUnloadNow"));
    CHECK(get && unload && unload() == S_OK);
    IClassFactory* factory = nullptr;
    CHECK(get(rfId, IID_PPV_ARGS(&factory)) == S_OK);
    CHECK(factory->CreateInstance(nullptr, rfId, reinterpret_cast<void**>(&driver)) == S_OK);
    factory->Release();
    CHECK(unload() == S_FALSE);
    char name[32]{};
    driver->getDriverName(name);
    CHECK(!strcmp(name,"RF-ASIO"));
    CHECK(driver->start() == ASE_InvalidMode);
    long a,b,c,d;
    CHECK(driver->getBufferSize(&a,&b,&c,&d) == ASE_OK && a == 32 && b == maxFrames && c == preferred && d == -1);
    int result = 0;
    if (argc == 5) {
        auto duration = atoi(argv[4]);
        CHECK(duration > 0 && duration <= 600000);
        result = !driver->init(nullptr) || test(atoi(argv[2]), atof(argv[3]), duration);
        if (result) {
            char error[124]{};
            driver->getErrorMessage(error);
            if (*error) fprintf(stderr, "Driver: %s\n", error);
        }
    }
    driver->Release();
    CHECK(unload() == S_OK);
    FreeLibrary(dll);
    CoUninitialize();
    return result;
}
