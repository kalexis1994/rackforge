#pragma once
#include "api.h"
#include "wave_rt.h"
#include "settings.h"
#include "timing.h"
#include "../../audio/packet_writer.h"
#include <audioclient.h>
#include <avrt.h>
#include <ksmedia.h>
#include <algorithm>
#include <cmath>
#include <cstring>
#include <cstdint>

// The worker owns all audio COM interfaces from activation through release.
// The control thread only sends commands and waits for their completion.
struct Native : rackforge::PacketWriter {
    wchar_t id[1024]{};
    bool exclusive = false;
    DWORD rate = 0, period = 0;
    UINT32 capacity = 0;
    Metrics metrics{};
    long latency = 0;
    HANDLE request = nullptr, reply = nullptr, audio = nullptr, worker = nullptr;
    enum Command { Start, Stop, Close } command = Close;
    HRESULT result = S_OK;
    ComPtr<IAudioClient> client;
    ComPtr<IAudioRenderClient> sink;
    WAVEFORMATEXTENSIBLE format{};
    LONGLONG budgetTicks = 0;
    KernelStream ks;
    StreamTiming timing;
    bool useKS = false;

    HRESULT init() {
        auto saved = Settings::load();
        wchar_t backend[32]{};
        DWORD specified = GetEnvironmentVariableW(L"RF_ASIO_BACKEND", backend, 32);
        if (specified >= 32) return E_INVALIDARG;
        wchar_t mode[4]{};
        DWORD hasMode = GetEnvironmentVariableW(L"RF_ASIO_EXCLUSIVE", mode, 4);
        useKS = specified ? !_wcsicmp(backend, L"ks") : !hasMode && saved.backend == 2;
        exclusive = hasMode ? mode[0] == L'1' : saved.backend == 1;
        DWORD length = GetEnvironmentVariableW(L"RF_ASIO_ENDPOINT", id, 1024);
        if (length >= 1024) return E_INVALIDARG;
        if (!length && !specified && !hasMode && saved.endpoint[0]) {
            wcscpy_s(id, saved.endpoint);
            length = DWORD(wcslen(id));
        }

        ComPtr<IMMDeviceEnumerator> devices;
        HRESULT hr = enumerator(devices);
        if (FAILED(hr)) return hr;
        ComPtr<IMMDevice> device;
        hr = length ? devices->GetDevice(id, &device) :
            devices->GetDefaultAudioEndpoint(eRender, eMultimedia, &device);
        if (FAILED(hr)) return hr;
        if (useKS) {
            exclusive = true;
            hr = ks.find(device.Get());
            if (FAILED(hr)) return hr;
        }
        if (length) return S_OK;
        wchar_t* value = nullptr;
        hr = device->GetId(&value);
        if (FAILED(hr)) return hr;
        if (wcslen(value) >= 1024) hr = E_INVALIDARG;
        else wcscpy_s(id, value);
        CoTaskMemFree(value);
        return hr;
    }
    HRESULT activate(ComPtr<IAudioClient>& dest) const {
        ComPtr<IMMDeviceEnumerator> devices;
        HRESULT hr = enumerator(devices);
        if (FAILED(hr)) return hr;
        ComPtr<IMMDevice> device;
        hr = devices->GetDevice(id, &device);
        if (FAILED(hr)) return hr;
        return device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                reinterpret_cast<void**>(dest.ReleaseAndGetAddressOf()));
    }
    static WAVEFORMATEXTENSIBLE makeFormat(DWORD hz, WORD channels, DWORD mask,
                                           WORD bits, WORD valid, bool floating) {
        WAVEFORMATEXTENSIBLE f{};
        auto& w = f.Format;
        w.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
        w.nChannels = channels;
        w.nSamplesPerSec = hz;
        w.wBitsPerSample = bits;
        w.nBlockAlign = channels * (bits / 8);
        w.nAvgBytesPerSec = hz * w.nBlockAlign;
        w.cbSize = sizeof(f) - sizeof(w);
        f.Samples.wValidBitsPerSample = valid;
        f.dwChannelMask = mask;
        f.SubFormat = floating ? KSDATAFORMAT_SUBTYPE_IEEE_FLOAT : KSDATAFORMAT_SUBTYPE_PCM;
        return f;
    }
    HRESULT choose(IAudioClient* test, DWORD hz, WAVEFORMATEXTENSIBLE& f) const {
        WAVEFORMATEX* mix = nullptr;
        HRESULT hr = test->GetMixFormat(&mix);
        if (FAILED(hr)) return hr;
        WORD channels = mix->nChannels;
        DWORD mask = mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE ?
            reinterpret_cast<WAVEFORMATEXTENSIBLE*>(mix)->dwChannelMask : 0;
        if (!exclusive && mix->nSamplesPerSec == hz && channels >= 2 && channels <= 8 &&
            mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE && mix->wBitsPerSample == 32 &&
            reinterpret_cast<WAVEFORMATEXTENSIBLE*>(mix)->SubFormat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT) {
            f = *reinterpret_cast<WAVEFORMATEXTENSIBLE*>(mix);
            CoTaskMemFree(mix);
            return S_OK;
        }
        CoTaskMemFree(mix);
        if (!exclusive) {
            // The shared engine can convert a stereo float stream at a different rate.
            f = makeFormat(hz, 2, 3, 32, 32, true);
            return S_OK;
        }
        for (WORD n : {WORD(2), channels}) {
            if (n < 2 || n > 8) continue;
            struct Encoding { WORD bits, valid; bool floating; };
            // Prefer 32-bit containers. Stereo then aligns 144 frames to
            // 128-byte HD Audio packets without rounding up to 160 frames.
            constexpr Encoding candidates[] = {{32,32,true}, {32,32,false}, {32,24,false},
                                                {32,16,false}, {24,24,false}, {16,16,false}};
            for (auto [bits, valid, floating] : candidates) {
                f = makeFormat(hz, n, n == 2 ? 3 : mask, bits, valid, floating);
                if (test->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.Format, nullptr) == S_OK)
                    return S_OK;
                if (n == 2 && bits == 16) {
                    f.Format.wFormatTag = WAVE_FORMAT_PCM;
                    f.Format.cbSize = 0;
                    if (test->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.Format, nullptr) == S_OK)
                        return S_OK;
                }
            }
            if (channels == 2) break;
        }
        return AUDCLNT_E_UNSUPPORTED_FORMAT;
    }
    bool supports(DWORD hz) const {
        ComPtr<IAudioClient> test;
        WAVEFORMATEXTENSIBLE f{};
        return SUCCEEDED(activate(test)) && SUCCEEDED(choose(test.Get(), hz, f));
    }
    HRESULT prepareKS() {
        HRESULT hr = AUDCLNT_E_UNSUPPORTED_FORMAT;
        for (WORD n : {WORD(2), WORD(8)}) {
            for (WORD valid : {32, 24, 16}) {
                format = makeFormat(rate, n, n == 2 ? 3 : 0x63f, valid == 16 ? 16 : 32, valid, false);
                hr = ks.connect(format, block, audio);
                if (SUCCEEDED(hr)) {
                    period = ks.half / format.Format.nBlockAlign;
                    capacity = 2 * period;
                    latency = long(period + ks.fifo);
                    LARGE_INTEGER hz;
                    QueryPerformanceFrequency(&hz);
                    budgetTicks = hz.QuadPart * period / rate;
                    return S_OK;
                }
            }
        }
        return hr;
    }
    HRESULT prepare() {
        if (useKS) return prepareKS();
        HRESULT hr = activate(client);
        if (FAILED(hr)) return hr;
        hr = choose(client.Get(), rate, format);
        if (FAILED(hr)) return hr;
        REFERENCE_TIME minimum = 0, normal = 0;
        hr = client->GetDevicePeriod(&normal, &minimum);
        if (FAILED(hr)) return hr;
        constexpr DWORD events = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        if (exclusive) {
            // Request the ASIO block even below the advertised minimum. Some
            // endpoints clamp it, others require an aligned retry on a new client.
            REFERENCE_TIME duration = (10000000LL * block + rate / 2) / rate;
            for (int attempt = 0; attempt < 3; ++attempt) {
                hr = client->Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, events, duration,
                                        duration, &format.Format, nullptr);
                if (SUCCEEDED(hr)) break;
                if (hr == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) {
                    UINT32 aligned = 0;
                    if (FAILED(client->GetBufferSize(&aligned)) || !aligned) return hr;
                    duration = (10000000LL * aligned + rate / 2) / rate;
                } else if (duration < minimum) duration = minimum;
                else return hr;
                client.Reset();
                hr = activate(client);
                if (FAILED(hr)) return hr;
                if (attempt == 2) return AUDCLNT_E_INVALID_DEVICE_PERIOD;
            }
        } else {
            ComPtr<IAudioClient3> low;
            UINT32 def, step, min, max;
            hr = client.As(&low);
            if (SUCCEEDED(hr))
                hr = low->GetSharedModeEnginePeriod(&format.Format, &def, &step, &min, &max);
            if (SUCCEEDED(hr)) {
                period = min;
                hr = low->InitializeSharedAudioStream(events, min, &format.Format, nullptr);
            }
            if (FAILED(hr)) {
                low.Reset();
                client.Reset();
                hr = activate(client);
                if (FAILED(hr)) return hr;
                period = DWORD((normal * rate + 5000000) / 10000000);
                hr = client->Initialize(AUDCLNT_SHAREMODE_SHARED, events |
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    0, 0, &format.Format, nullptr);
            }
        }
        if (FAILED(hr)) return hr;
        hr = client->GetBufferSize(&capacity);
        if (FAILED(hr) || !capacity) return FAILED(hr) ? hr : E_FAIL;
        if (exclusive) period = capacity;
        LARGE_INTEGER frequency;
        QueryPerformanceFrequency(&frequency);
        budgetTicks = frequency.QuadPart * period / rate;
        REFERENCE_TIME streamTime = 0;
        if (FAILED(client->GetStreamLatency(&streamTime))) streamTime = -1;
        metrics = {long(minimum), long(period), long(capacity), long(streamTime)};
        latency = long(capacity);
        hr = client->SetEventHandle(audio);
        if (FAILED(hr)) return hr;
        return client->GetService(IID_PPV_ARGS(&sink));
    }

    void interleave(BYTE* dest, UINT32 count) {
        PacketWriter::interleave(dest, count, {format.Format.nChannels, format.Format.wBitsPerSample,
            format.Samples.wValidBitsPerSample, format.SubFormat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT});
    }
    HRESULT fill(UINT32 count) {
        if (!count) return S_OK;
        BYTE* dest = nullptr;
        HRESULT hr = sink->GetBuffer(count, &dest);
        if (FAILED(hr)) return hr;
        interleave(dest, count);
        return sink->ReleaseBuffer(count, 0);
    }
    HRESULT begin() {
        offset = block;
        missedDeadline = false;
        ResetEvent(audio);
        if (useKS) return ks.start();
        BYTE* data = nullptr;
        HRESULT hr = sink->GetBuffer(capacity, &data);
        if (FAILED(hr)) return hr;
        hr = sink->ReleaseBuffer(capacity, AUDCLNT_BUFFERFLAGS_SILENT);
        return FAILED(hr) ? hr : client->Start();
    }
    HRESULT pump() {
        LARGE_INTEGER before, after;
        QueryPerformanceCounter(&before);
        UINT32 padding = 0;
        if (useKS) {
            BYTE* dest = nullptr;
            HRESULT hr = ks.writable(dest);
            if (FAILED(hr)) return hr;
            auto ready = timing.enabled ? StreamTiming::now() : 0;
            if (timing.enabled && hr == S_FALSE)
                timing.record(before.QuadPart, ready, ready, budgetTicks, true);
            if (hr == S_FALSE) { missedDeadline = true; return S_OK; }
            interleave(dest, period);
            hr = ks.submit();
            if (FAILED(hr)) return hr;
            QueryPerformanceCounter(&after);
            if (timing.enabled)
                timing.record(before.QuadPart, ready, after.QuadPart, budgetTicks, false);
            if (after.QuadPart - before.QuadPart > budgetTicks) missedDeadline = true;
            return S_OK;
        }
        if (!exclusive) {
            HRESULT hr = client->GetCurrentPadding(&padding);
            if (FAILED(hr)) return hr;
        }
        HRESULT hr = fill(capacity - padding);
        QueryPerformanceCounter(&after);
        // Report work exceeding a full engine period. Event-arrival jitter
        // alone isn't evidence that the device lost audio.
        if (after.QuadPart - before.QuadPart > budgetTicks) missedDeadline = true;
        return hr;
    }
    HRESULT halt() { return useKS ? ks.stop() : client->Stop(); }
    void loop() {
        result = prepare();
        SetEvent(reply);
        if (FAILED(result)) return;
        HANDLE events[]{request, audio};
        bool playing = false;
        HRESULT streamError = S_OK;
        DWORD task = 0;
        HANDLE scheduling = nullptr;
        for (;;) {
            if (useKS) events[1] = ks.signal();
            DWORD event = WaitForMultipleObjects(playing ? 2 : 1, events, FALSE, playing ? 2000 : INFINITE);
            if (event != WAIT_OBJECT_0) {
                streamError = event == WAIT_OBJECT_0 + 1 ? pump() : HRESULT_FROM_WIN32(ERROR_TIMEOUT);
                if (FAILED(streamError)) {
                    halt();
                    playing = false;
                    if (scheduling) AvRevertMmThreadCharacteristics(scheduling);
                    scheduling = nullptr;
                }
                continue;
            }
            if (command == Close) break;
            if (command == Start) {
                scheduling = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
                if (scheduling) AvSetMmThreadPriority(scheduling, AVRT_PRIORITY_CRITICAL);
                streamError = result = begin();
                playing = SUCCEEDED(result);
            } else {
                result = playing ? halt() : streamError;
                HRESULT reset = useKS ? S_OK : client->Reset();
                if (SUCCEEDED(result)) result = reset;
                playing = false;
            }
            if (!playing && scheduling) {
                AvRevertMmThreadCharacteristics(scheduling);
                scheduling = nullptr;
            }
            SetEvent(reply);
        }
        if (playing) halt();
        if (scheduling) AvRevertMmThreadCharacteristics(scheduling);
    }
    static DWORD WINAPI run(void* context) {
        auto& self = *static_cast<Native*>(context);
        HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (FAILED(hr)) { self.result = hr; SetEvent(self.reply); return 0; }
        self.loop();
        self.ks.close();
        self.sink.Reset();
        self.client.Reset();
        CoUninitialize();
        return 0;
    }
    HRESULT open(DWORD hz, DWORD frames, Render fn, void* ctx) {
        rate = hz; block = frames; render = fn; context = ctx;
        request = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        reply = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        audio = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        if (request && reply && audio)
            worker = CreateThread(nullptr, 0, run, this, 0, nullptr);
        if (!worker) { close(); return E_OUTOFMEMORY; }
        WaitForSingleObject(reply, INFINITE);
        if (FAILED(result)) close();
        return result;
    }
    HRESULT send(Command cmd) {
        command = cmd;
        SetEvent(request);
        WaitForSingleObject(reply, INFINITE);
        return result;
    }
    HRESULT start() {
        if (useKS) timing.reset();
        return send(Start);
    }
    HRESULT stop() {
        auto hr = send(Stop);
        if (useKS) timing.report(ks.position != nullptr);
        return hr;
    }
    void close() {
        if (worker) {
            command = Close;
            SetEvent(request);
            WaitForSingleObject(worker, INFINITE);
            CloseHandle(worker);
        }
        if (request) CloseHandle(request);
        if (reply) CloseHandle(reply);
        if (audio) CloseHandle(audio);
        worker = request = reply = audio = nullptr;
    }
};
