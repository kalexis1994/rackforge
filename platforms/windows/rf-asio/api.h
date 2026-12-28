#pragma once
#include <windows.h>
#include <objbase.h>
#include <iasiodrv.h>

// ASIO hosts request the driver's CLSID as the interface ID.
inline constexpr GUID rfId = {0x39b6dae3,0x7841,0x42ed,{0xb7,0x74,0x42,0xf6,0xb8,0x09,0xdc,0xaa}};
inline constexpr long maxFrames = 2048;
inline constexpr long preferred = 64;
inline constexpr long rfMetrics = 0x52464D31;
struct Metrics {
    long minimum100ns, periodFrames, capacityFrames, stream100ns;
};
inline constexpr long rfKsMetrics = 0x52464B31;
struct KsMetrics {
    long waveRT, periodFrames, queueFrames, fifoFrames;
};
