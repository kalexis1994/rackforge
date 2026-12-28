#pragma once
#include <windows.h>
#include <algorithm>
#include <cstdio>

// Single writer. No formatting, allocations, locks or I/O on the callback.
// Counters are read by the control thread only after Stop acknowledges.
struct StreamTiming {
    struct Window {
        LONGLONG packets{}, duplicates{}, late{}, slow{}, maxGap{}, maxPosition{},
                 maxHost{}, maxDelivery{}, maxPacket{};
    } startup, live;
    bool enabled{};
    LONGLONG frequency{}, first{}, previous{}, host{};
    static LONGLONG now() {
        LARGE_INTEGER t;
        QueryPerformanceCounter(&t);
        return t.QuadPart;
    }
    void reset() {
        *this = {};
        wchar_t flag[4]{};
        enabled = GetEnvironmentVariableW(L"RF_ASIO_TRACE", flag, 4) == 1 && flag[0] == L'1';
        LARGE_INTEGER hz;
        QueryPerformanceFrequency(&hz);
        frequency = hz.QuadPart;
    }
    void record(LONGLONG begin, LONGLONG ready, LONGLONG end, LONGLONG budget, bool duplicate) {
        if (!first) first = begin;
        auto& w = begin - first < 3 * frequency ? startup : live;
        ++w.packets;
        w.duplicates += duplicate;
        if (previous) {
            w.maxGap = std::max(w.maxGap, begin - previous);
            w.late += (begin - previous) * 2 > 3 * budget;
        }
        previous = begin;
        w.slow += end - begin > budget;
        w.maxPosition = std::max(w.maxPosition, ready - begin);
        w.maxHost = std::max(w.maxHost, host);
        w.maxDelivery = std::max(w.maxDelivery, end - ready - host);
        w.maxPacket = std::max(w.maxPacket, end - begin);
        host = 0;
    }
    void report(bool mapped) const {
        if (!enabled) return;
        auto us = [&](LONGLONG ticks) { return ticks * 1000000 / frequency; };
        for (auto w : {&startup, &live}) {
            char line[512];
            int n = snprintf(line, sizeof line,
                "RF_ASIO_KS phase=%s mapped=%d packets=%lld duplicates=%lld gap_over_150pct=%lld "
                "over_budget=%lld max_gap_us=%lld max_position_us=%lld max_host_us=%lld "
                "max_delivery_us=%lld max_packet_us=%lld\r\n",
                w == &startup ? "startup" : "live", mapped, w->packets, w->duplicates,
                w->late, w->slow, us(w->maxGap), us(w->maxPosition), us(w->maxHost),
                us(w->maxDelivery), us(w->maxPacket));
            DWORD written;
            if (n > 0 && n < int(sizeof line))
                WriteFile(GetStdHandle(STD_ERROR_HANDLE), line, n, &written, nullptr);
        }
    }
};
