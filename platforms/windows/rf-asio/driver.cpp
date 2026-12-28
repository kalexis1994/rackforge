#include "api.h"
#ifdef RF_PORTAUDIO
#include "endpoint.h"
#else
#include "native.h"
#endif
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <mutex>
#include <new>

namespace {
std::atomic<long> objects{};
std::mutex lifecycle;

struct Driver final : IASIO {
    std::atomic<ULONG> refs{1};
    bool initialized = false, running = false, timed = false, overload = false;
    char error[124]{};
#ifdef RF_PORTAUDIO
    PaStream* stream = nullptr;
    PaWasapiStreamInfo wasapi{};
    PaStreamParameters output{};
#else
    Native native;
    bool stream = false;
#endif
    ASIOCallbacks host{};
    double rate = 48000;
    long frames = preferred, index = 0;
    bool active[2]{};
    alignas(64) float data[2][2][maxFrames]{};
    std::atomic<unsigned long long> position{}, timestamp{}, sequence{};
    unsigned long long next = 0, frequency = 0;

    Driver() { ++objects; }
    ~Driver() {
        if (stream) disposeBuffers();
#ifdef RF_PORTAUDIO
        if (initialized) {
            std::lock_guard guard(lifecycle);
            Pa_Terminate();
        }
#else
        native.close();
#endif
        --objects;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** ptr) override {
        if (!ptr) return E_POINTER;
        *ptr = nullptr;
        if (id != IID_IUnknown && id != rfId) return E_NOINTERFACE;
        *ptr = static_cast<IASIO*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG remaining = --refs;
        if (!remaining) delete this;
        return remaining;
    }
#ifdef RF_PORTAUDIO
    ASIOError fail(PaError code) {
        snprintf(error, sizeof error, "%s", Pa_GetErrorText(code));
        return ASE_HWMalfunction;
    }
    ASIOBool init(void*) override {
        std::lock_guard guard(lifecycle);
        if (initialized) return ASIOTrue;
        auto result = Pa_Initialize();
        if (result != paNoError) { fail(result); return ASIOFalse; }
        const auto* api = Pa_GetHostApiInfo(Pa_HostApiTypeIdToHostApiIndex(paWASAPI));
        auto device = api ? endpoint(*api) : paNoDevice;
        if (device == paNoDevice) {
            fail(paDeviceUnavailable);
            Pa_Terminate();
            return ASIOFalse;
        }
        char mode[4]{};
        bool exclusive = GetEnvironmentVariableA("RF_ASIO_EXCLUSIVE", mode, sizeof mode) == 1
                         && mode[0] == '1';
        wasapi.size = sizeof wasapi;
        wasapi.hostApiType = paWASAPI;
        wasapi.version = 1;
        wasapi.flags = paWinWasapiThreadPriority |
                       (exclusive ? paWinWasapiExclusive : paWinWasapiAutoConvert);
        wasapi.threadPriority = eThreadPriorityProAudio;
        output = {device, 2, paFloat32 | paNonInterleaved, 0.0, &wasapi};
        LARGE_INTEGER hz;
        QueryPerformanceFrequency(&hz);
        frequency = hz.QuadPart;
        initialized = true;
        for (double hz : {48000., 44100., 96000.}) {
            if (setSampleRate(hz) == ASE_OK) return ASIOTrue;
        }
        // Some surround endpoints only accept their native channel count.
        const int channels = Pa_GetDeviceInfo(device)->maxOutputChannels;
        if (exclusive && channels > 2 && channels <= 8) {
            output.channelCount = channels;
            for (double hz : {48000., 44100., 96000.}) {
                if (setSampleRate(hz) == ASE_OK) return ASIOTrue;
            }
        }
        fail(paInvalidSampleRate);
        Pa_Terminate();
        initialized = false;
        return ASIOFalse;
    }
#else
    ASIOError fail(HRESULT code) {
        snprintf(error, sizeof error, "%s HRESULT 0x%08lX", native.useKS ? "KS" : "WASAPI", ULONG(code));
        return ASE_HWMalfunction;
    }
    ASIOBool init(void*) override {
        if (initialized) return ASIOTrue;
        LARGE_INTEGER hz;
        QueryPerformanceFrequency(&hz);
        frequency = hz.QuadPart;
        auto hr = native.init();
        if (FAILED(hr)) { fail(hr); return ASIOFalse; }
        initialized = true;
        for (double candidate : {48000., 44100., 96000.}) {
            if (setSampleRate(candidate) == ASE_OK) return ASIOTrue;
        }
        initialized = false;
        fail(AUDCLNT_E_UNSUPPORTED_FORMAT);
        return ASIOFalse;
    }
#endif
    void getDriverName(char* name) override { strcpy_s(name, 32, "RF-ASIO"); }
    long getDriverVersion() override { return 1; }
    void getErrorMessage(char* text) override { strcpy_s(text, 124, error); }
    ASIOError getChannels(long* in, long* out) override {
        if (!in || !out) return ASE_InvalidParameter;
        *in = 0; *out = 2;
        return ASE_OK;
    }
    ASIOError getBufferSize(long* min, long* max, long* pref, long* step) override {
        if (!min || !max || !pref || !step) return ASE_InvalidParameter;
        *min = 32; *max = maxFrames; *pref = preferred; *step = -1;
        return ASE_OK;
    }
    ASIOError getLatencies(long* in, long* out) override {
        if (!in || !out) return ASE_InvalidParameter;
        *in = 0;
#ifdef RF_PORTAUDIO
        const auto* info = stream ? Pa_GetStreamInfo(stream) : nullptr;
        *out = info ? std::lround(info->outputLatency * rate) : preferred;
#else
        *out = stream ? native.latency : preferred;
#endif
        return ASE_OK;
    }
    ASIOError canSampleRate(double hz) override {
        if (!initialized) return ASE_InvalidMode;
        if (hz != 44100 && hz != 48000 && hz != 96000) return ASE_NoClock;
        if (stream) return hz == rate ? ASE_OK : ASE_NoClock;
#ifdef RF_PORTAUDIO
        return Pa_IsFormatSupported(nullptr, &output, hz) == paFormatIsSupported
            ? ASE_OK : ASE_NoClock;
#else
        return native.supports(DWORD(hz)) ? ASE_OK : ASE_NoClock;
#endif
    }
    ASIOError getSampleRate(double* hz) override {
        if (!hz) return ASE_InvalidParameter;
        *hz = rate;
        return ASE_OK;
    }
    ASIOError setSampleRate(double hz) override {
        if (stream && hz != rate) return ASE_InvalidMode;
        auto supported = canSampleRate(hz);
        if (supported == ASE_OK) rate = hz;
        return supported;
    }
    ASIOError getClockSources(ASIOClockSource* clock, long* count) override {
        if (!clock || !count || *count < 1) return ASE_InvalidParameter;
        *count = 1;
        *clock = {0, -1, -1, ASIOTrue, "WASAPI"};
        return ASE_OK;
    }
    ASIOError setClockSource(long id) override { return id == 0 ? ASE_OK : ASE_InvalidParameter; }
    ASIOError getChannelInfo(ASIOChannelInfo* info) override {
        if (!info || info->isInput || info->channel < 0 || info->channel > 1)
            return ASE_InvalidParameter;
        info->type = ASIOSTFloat32LSB;
        info->channelGroup = 0;
        info->isActive = active[info->channel];
        strcpy_s(info->name, info->channel ? "Right" : "Left");
        return ASE_OK;
    }
    ASIOError getSamplePosition(ASIOSamples* pos, ASIOTimeStamp* stamp) override {
        if (!pos || !stamp) return ASE_InvalidParameter;
        for (;;) {
            auto version = sequence.load();
            if (!version) return ASE_SPNotAdvancing;
            auto p = position.load(), t = timestamp.load();
            if (!(version & 1) && version == sequence.load()) {
                *pos = {ULONG(p >> 32), ULONG(p)};
                *stamp = {ULONG(t >> 32), ULONG(t)};
                return ASE_OK;
            }
        }
    }
#ifdef RF_PORTAUDIO
    static int callback(const void*, void* out, unsigned long count,
                        const PaStreamCallbackTimeInfo*, PaStreamCallbackFlags flags, void* ctx) {
        auto& d = *static_cast<Driver*>(ctx);
        if (!out || count != ULONG(d.frames)) return paAbort;
        bool underflow = flags & paOutputUnderflow;
#else
    static void callback(void* ctx, const float** channels, bool underflow) {
        auto& d = *static_cast<Driver*>(ctx);
        auto count = d.frames;
#endif
        LARGE_INTEGER qpc;
        QueryPerformanceCounter(&qpc);
        const auto ticks = qpc.QuadPart;
        const auto ns = (ticks / d.frequency) * 1000000000ULL +
                        (ticks % d.frequency) * 1000000000ULL / d.frequency;
        ++d.sequence;
        d.position = d.next;
        d.timestamp = ns;
        ++d.sequence;
        if (underflow && d.overload)
            d.host.asioMessage(kAsioOverload, 0, nullptr, nullptr);

        // Direct processing: consume this very block as soon as the host returns.
        // No worker queue, extra block of staging or wait for outputReady.
        if (d.timed) {
            ASIOTime time{};
            auto& info = time.timeInfo;
            info.speed = 1;
            info.sampleRate = d.rate;
            info.flags = kSamplePositionValid | kSystemTimeValid | kSampleRateValid;
            d.getSamplePosition(&info.samplePosition, &info.systemTime);
            d.host.bufferSwitchTimeInfo(&time, d.index, ASIOTrue);
        } else {
            d.host.bufferSwitch(d.index, ASIOTrue);
        }
#ifdef RF_PORTAUDIO
        auto dst = static_cast<float**>(out);
        for (int ch = 0; ch < d.output.channelCount; ++ch) {
            if (ch < 2 && d.active[ch]) std::copy_n(d.data[ch][d.index], count, dst[ch]);
            else std::fill_n(dst[ch], count, 0.0f);
        }
#else
        if (d.native.timing.enabled) d.native.timing.host += StreamTiming::now() - ticks;
        for (int ch = 0; ch < 2; ++ch)
            channels[ch] = d.active[ch] ? d.data[ch][d.index] : nullptr;
#endif
        d.index ^= 1;
        d.next += count;
#ifdef RF_PORTAUDIO
        return paContinue;
#endif
    }
    ASIOError createBuffers(ASIOBufferInfo* buffers, long n, long size, ASIOCallbacks* cb) override {
        if (!initialized || stream) return ASE_InvalidMode;
        if (!buffers || !cb || !cb->bufferSwitch || n < 1 || n > 2 ||
            size < 32 || size > maxFrames || (size & (size - 1))) return ASE_InvalidParameter;
        bool selected[2]{};
        for (int i = 0; i < n; ++i) {
            auto ch = buffers[i].channelNum;
            if (buffers[i].isInput || ch < 0 || ch > 1 || selected[ch]) return ASE_InvalidParameter;
            selected[ch] = true;
        }
#ifdef RF_PORTAUDIO
        PaStream* candidate = nullptr;
        auto result = Pa_OpenStream(&candidate, nullptr, &output, rate, size, paNoFlag, callback, this);
        if (result != paNoError) return fail(result);
        stream = candidate;
#else
        auto hr = native.open(DWORD(rate), size, callback, this);
        if (FAILED(hr)) return fail(hr);
        stream = true;
#endif
        host = *cb;
        frames = size;
        timed = host.bufferSwitchTimeInfo && host.asioMessage &&
                host.asioMessage(kAsioSupportsTimeInfo, 0, nullptr, nullptr) == 1;
        overload = host.asioMessage &&
                   host.asioMessage(kAsioSelectorSupported, kAsioOverload, nullptr, nullptr) == 1;
        for (int i = 0; i < n; ++i) {
            auto ch = buffers[i].channelNum;
            active[ch] = true;
            for (int j = 0; j < 2; ++j) buffers[i].buffers[j] = data[ch][j];
        }
        return ASE_OK;
    }
    ASIOError start() override {
        if (!stream || running) return ASE_InvalidMode;
        index = 0; next = 0; sequence = 0;
        memset(data, 0, sizeof data);
#ifdef RF_PORTAUDIO
        auto result = Pa_StartStream(stream);
        if (result != paNoError) return fail(result);
#else
        auto hr = native.start();
        if (FAILED(hr)) return fail(hr);
#endif
        running = true;
        return ASE_OK;
    }
    ASIOError stop() override {
        if (!running) return ASE_InvalidMode;
#ifdef RF_PORTAUDIO
        auto result = Pa_AbortStream(stream);
        if (result != paNoError && result != paStreamIsStopped) return fail(result);
#else
        auto hr = native.stop();
        if (FAILED(hr)) { running = false; sequence = 0; return fail(hr); }
#endif
        running = false;
        sequence = 0;
        return ASE_OK;
    }
    ASIOError disposeBuffers() override {
        if (!stream) return ASE_InvalidMode;
        if (running) stop();
#ifdef RF_PORTAUDIO
        auto result = Pa_CloseStream(stream);
        stream = nullptr;
        active[0] = active[1] = running = false;
        sequence = 0;
        return result == paNoError ? ASE_OK : fail(result);
#else
        native.close();
        stream = false;
        active[0] = active[1] = running = false;
        sequence = 0;
        return ASE_OK;
#endif
    }
    ASIOError outputReady() override { return ASE_OK; }
    ASIOError controlPanel() override {
#ifdef RF_PORTAUDIO
        return ASE_NotPresent;
#else
        auto result = Panel{}.show();
        if (result == -1) return ASE_HWMalfunction;
        if (result == IDOK && stream && host.asioMessage &&
            host.asioMessage(kAsioSelectorSupported, kAsioResetRequest, nullptr, nullptr) == 1)
            host.asioMessage(kAsioResetRequest, 0, nullptr, nullptr);
        return ASE_OK;
#endif
    }
    ASIOError future(long selector, void* data) override {
#ifndef RF_PORTAUDIO
        if (selector == rfKsMetrics && stream && data && native.useKS) {
            *static_cast<KsMetrics*>(data) = {native.ks.realtime, long(native.period),
                long(native.capacity), long(native.ks.fifo)};
            return ASE_SUCCESS;
        }
        if (selector == rfMetrics && stream && data && !native.useKS) {
            *static_cast<Metrics*>(data) = native.metrics;
            return ASE_SUCCESS;
        }
#endif
        return ASE_NotPresent;
    }
};

struct Factory final : IClassFactory {
    std::atomic<ULONG> refs{1};
    Factory() { ++objects; }
    ~Factory() { --objects; }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** ptr) override {
        if (!ptr) return E_POINTER;
        *ptr = nullptr;
        if (id != IID_IUnknown && id != IID_IClassFactory) return E_NOINTERFACE;
        *ptr = static_cast<IClassFactory*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override {
        auto remaining = --refs;
        if (!remaining) delete this;
        return remaining;
    }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID id, void** ptr) override {
        if (!ptr) return E_POINTER;
        *ptr = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        auto driver = new(std::nothrow) Driver;
        if (!driver) return E_OUTOFMEMORY;
        auto result = driver->QueryInterface(id, ptr);
        driver->Release();
        return result;
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL lock) override {
        objects += lock ? 1 : -1;
        return S_OK;
    }
};
}

STDAPI DllCanUnloadNow() {
    return objects == 0 ? S_OK : S_FALSE;
}
STDAPI DllGetClassObject(REFCLSID cls, REFIID id, void** ptr) {
    if (!ptr) return E_POINTER;
    *ptr = nullptr;
    if (cls != rfId) return CLASS_E_CLASSNOTAVAILABLE;
    auto factory = new(std::nothrow) Factory;
    if (!factory) return E_OUTOFMEMORY;
    auto result = factory->QueryInterface(id, ptr);
    factory->Release();
    return result;
}
