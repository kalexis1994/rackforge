#pragma once
#include "devices.h"
#include <audioclient.h>
#include <winioctl.h>
#include <ks.h>
#include <ksmedia.h>
#include <setupapi.h>
#include <memory>
#include <algorithm>

template<class F> void renderFilters(F visit) {
    HDEVINFO devs = SetupDiGetClassDevsW(&KSCATEGORY_AUDIO, nullptr, nullptr,
                                        DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
    if (devs == INVALID_HANDLE_VALUE) return;
    SP_DEVICE_INTERFACE_DATA iface{sizeof(iface)};
    for (DWORD i = 0; SetupDiEnumDeviceInterfaces(devs, nullptr, &KSCATEGORY_AUDIO, i, &iface); ++i) {
        SP_DEVICE_INTERFACE_DATA alias{sizeof(alias)};
        if (!SetupDiGetDeviceInterfaceAlias(devs, &iface, &KSCATEGORY_RENDER, &alias)) continue;
        bool rt = SetupDiGetDeviceInterfaceAlias(devs, &iface, &KSCATEGORY_REALTIME, &alias);
        alignas(SP_DEVICE_INTERFACE_DETAIL_DATA_W) BYTE storage[4096]{};
        auto detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_W*>(storage);
        detail->cbSize = sizeof(*detail);
        if (SetupDiGetDeviceInterfaceDetailW(devs, &iface, detail, sizeof(storage), nullptr, nullptr))
            visit(detail->DevicePath, rt);
    }
    SetupDiDestroyDeviceInfoList(devs);
}

struct KernelStream {
    // WaveCyclic pins complete writes in submission order. Each packet owns
    // its event and stays alive until completion, including on cancellation.
    struct Packet {
        KSSTREAM_HEADER header{};
        OVERLAPPED op{};
        std::unique_ptr<BYTE[]> bytes;
        bool pending = false;
    } packets[2];
    bool realtime = true;
    unsigned next = 0;
    BYTE* previous = nullptr;
    // WaveRT owns the mapping for the lifetime of this pin. Only use a
    // naturally aligned 32-bit byte counter with no scaling.
    volatile const ULONG* position = nullptr;
    HANDLE signal() const { return realtime ? event : packets[next].op.hEvent; }
    HANDLE filter = INVALID_HANDLE_VALUE, pin = INVALID_HANDLE_VALUE;
    HANDLE io = nullptr, event = nullptr;
    KSRTAUDIO_BUFFER buffer{};
    DWORD half = 0, fifo = 0;
    ULONG pinId = 0;
    bool registered = false;
    wchar_t path[1024]{};

    static HRESULT property(HANDLE handle, HANDLE wait, void* in, DWORD size, void* out, DWORD bytes) {
        OVERLAPPED op{};
        op.hEvent = wait;
        ResetEvent(wait);
        DWORD done = 0;
        if (!DeviceIoControl(handle, IOCTL_KS_PROPERTY, in, size, out, bytes, &done, &op)) {
            DWORD err = GetLastError();
            if (err != ERROR_IO_PENDING) return HRESULT_FROM_WIN32(err);
            if (!GetOverlappedResult(handle, &op, &done, TRUE)) return HRESULT_FROM_WIN32(GetLastError());
        }
        return S_OK;
    }
    template<class T> HRESULT get(ULONG id, ULONG index, T& value) {
        KSP_PIN query{};
        query.Property = {KSPROPSETID_Pin, id, KSPROPERTY_TYPE_GET};
        query.PinId = index;
        return property(filter, io, &query, sizeof query, &value, sizeof value);
    }
    HRESULT find(IMMDevice* endpoint) {
        wchar_t* topology = nullptr;
        HRESULT hr = topologyId(endpoint, &topology);
        if (FAILED(hr)) return hr;
        const wchar_t* target = wcsstr(topology, L"\\\\?\\");
        if (!target) { CoTaskMemFree(topology); return E_INVALIDARG; }
        const auto slash = wcsrchr(target, L'\\');
        io = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!io) { CoTaskMemFree(topology); return E_OUTOFMEMORY; }
        int matches = 0;
        renderFilters([&](const wchar_t* candidate, bool rt) {
            if (!slash || _wcsnicmp(target, candidate, slash - target + 1) ||
                wcslen(candidate) >= 1024) return;
            filter = openFilter(candidate);
            if (filter == INVALID_HANDLE_VALUE) return;
            ULONG count = 0, sink = 0, sinks = 0;
            bool linked = !_wcsicmp(target, candidate);
            if (SUCCEEDED(get(KSPROPERTY_PIN_CTYPES, 0, count)) && count <= 256) {
                for (ULONG n = 0; n < count; ++n) {
                    KSPIN_DATAFLOW flow{};
                    KSPIN_COMMUNICATION type{};
                    if (SUCCEEDED(get(KSPROPERTY_PIN_DATAFLOW, n, flow)) && flow == KSPIN_DATAFLOW_IN &&
                        SUCCEEDED(get(KSPROPERTY_PIN_COMMUNICATION, n, type)) &&
                        (type == KSPIN_COMMUNICATION_SINK || type == KSPIN_COMMUNICATION_BOTH)) {
                        sink = n; ++sinks;
                    }
                    struct { KSPIN_PHYSICALCONNECTION link; wchar_t extra[1024]; } physical{};
                    if (SUCCEEDED(get(KSPROPERTY_PIN_PHYSICALCONNECTION, n, physical))) {
                        // KS uses the NT prefix, MMDevice uses the Win32 prefix.
                        auto name = physical.link.SymbolicLinkName;
                        physical.extra[1023] = 0;
                        if (wcslen(name) >= 4 && !_wcsicmp(target+4, name+4)) linked = true;
                    }
                }
            }
            CloseHandle(filter);
            filter = INVALID_HANDLE_VALUE;
            if (linked && sinks == 1) {
                wcscpy_s(path, candidate);
                pinId = sink;
                realtime = rt;
                ++matches;
            }
        });
        CoTaskMemFree(topology);
        CloseHandle(io); io = nullptr;
        return matches == 1 ? S_OK : HRESULT_FROM_WIN32(matches ? ERROR_DUP_NAME : ERROR_NOT_FOUND);
    }
    static HANDLE openFilter(const wchar_t* name) {
        return CreateFileW(name, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           nullptr, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, nullptr);
    }
    HRESULT state(KSSTATE value) {
        KSPROPERTY p{KSPROPSETID_Connection, KSPROPERTY_CONNECTION_STATE, KSPROPERTY_TYPE_SET};
        return property(pin, io, &p, sizeof p, &value, sizeof value);
    }
    HRESULT notify(ULONG id) {
        KSRTAUDIO_NOTIFICATION_EVENT_PROPERTY p{};
        p.Property = {KSPROPSETID_RtAudio, id, KSPROPERTY_TYPE_SET};
        p.NotificationEvent = event;
        auto copy = p;
        return property(pin, io, &p, sizeof p, &copy, sizeof copy);
    }
    HRESULT connect(const WAVEFORMATEXTENSIBLE& f, DWORD frames, HANDLE ready) {
        close();
        io = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!io) return E_OUTOFMEMORY;
        filter = openFilter(path);
        if (filter == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError());
        struct Request { KSPIN_CONNECT connection; KSDATAFORMAT data; WAVEFORMATEXTENSIBLE audio; } req{};
        auto& c = req.connection;
        c.Interface = {KSINTERFACESETID_Standard, realtime ? ULONG(KSINTERFACE_STANDARD_LOOPED_STREAMING)
                                                          : ULONG(KSINTERFACE_STANDARD_STREAMING), 0};
        c.Medium = {KSMEDIUMSETID_Standard, KSMEDIUM_TYPE_ANYINSTANCE, 0};
        c.PinId = pinId;
        c.Priority = {KSPRIORITY_NORMAL, 1};
        req.data.FormatSize = sizeof(KSDATAFORMAT) + sizeof(WAVEFORMATEX) + f.Format.cbSize;
        req.data.SampleSize = f.Format.nBlockAlign;
        req.data.MajorFormat = KSDATAFORMAT_TYPE_AUDIO;
        req.data.SubFormat = f.SubFormat;
        req.data.Specifier = KSDATAFORMAT_SPECIFIER_WAVEFORMATEX;
        req.audio = f;
        DWORD status = KsCreatePin(filter, &c, GENERIC_READ | GENERIC_WRITE, &pin);
        if (status) { pin = INVALID_HANDLE_VALUE; return HRESULT_FROM_WIN32(status); }
        if (!realtime) {
            // WaveCyclic USB writes below a millisecond can complete in
            // bursts. Keep ASIO blocks intact inside each submitted packet.
            while (frames * 1000 < f.Format.nSamplesPerSec) frames *= 2;
            KSALLOCATOR_FRAMING alloc{};
            KSPROPERTY q{KSPROPSETID_Connection, KSPROPERTY_CONNECTION_ALLOCATORFRAMING, KSPROPERTY_TYPE_GET};
            DWORD stride = f.Format.nBlockAlign;
            if (SUCCEEDED(property(pin, io, &q, sizeof q, &alloc, sizeof alloc))) {
                if (alloc.FrameSize > 65536 * stride) return E_INVALIDARG;
                auto required = (alloc.FrameSize + stride - 1) / stride;
                if (required > frames) frames *= (required + frames - 1) / frames;
            }
            half = frames * stride;
            fifo = 0;
            for (auto& packet : packets) {
                packet.bytes.reset(new(std::nothrow) BYTE[half]{});
                packet.op.hEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
                if (!packet.bytes || !packet.op.hEvent) return E_OUTOFMEMORY;
            }
            return S_OK;
        }
        KSRTAUDIO_BUFFER_PROPERTY_WITH_NOTIFICATION p{};
        p.Property = {KSPROPSETID_RtAudio, KSPROPERTY_RTAUDIO_BUFFER_WITH_NOTIFICATION, KSPROPERTY_TYPE_GET};
        p.NotificationCount = 2;
        p.RequestedBufferSize = frames * 2 * f.Format.nBlockAlign;
        HRESULT hr = property(pin, io, &p, sizeof p, &buffer, sizeof buffer);
        if (FAILED(hr)) return hr;
        if (!buffer.BufferAddress || !buffer.ActualBufferSize ||
            buffer.ActualBufferSize % (2 * f.Format.nBlockAlign)) return E_UNEXPECTED;
        half = buffer.ActualBufferSize / 2;
        event = ready;
        hr = notify(KSPROPERTY_RTAUDIO_REGISTER_NOTIFICATION_EVENT);
        if (FAILED(hr)) return hr;
        registered = true;
        KSRTAUDIO_HWREGISTER_PROPERTY request{};
        request.Property = {KSPROPSETID_RtAudio, KSPROPERTY_RTAUDIO_POSITIONREGISTER, KSPROPERTY_TYPE_GET};
        KSRTAUDIO_HWREGISTER reg{};
        auto statusReg = property(pin, io, &request, sizeof request, &reg, sizeof reg);
        if (SUCCEEDED(statusReg) &&
            reg.Register && reg.Width == 32 && reg.Numerator == reg.Denominator &&
            reinterpret_cast<ULONG_PTR>(reg.Register) % alignof(ULONG) == 0)
            position = static_cast<volatile const ULONG*>(reg.Register);
        KSPROPERTY query{KSPROPSETID_RtAudio, KSPROPERTY_RTAUDIO_HWLATENCY, KSPROPERTY_TYPE_GET};
        KSRTAUDIO_HWLATENCY hw{};
        fifo = SUCCEEDED(property(pin, io, &query, sizeof query, &hw, sizeof hw)) ?
            hw.FifoSize / f.Format.nBlockAlign : 0;
        return S_OK;
    }
    HRESULT submit() {
        if (realtime) { MemoryBarrier(); return S_OK; }
        auto& packet = packets[next];
        auto& h = packet.header;
        h = {};
        h.Size = sizeof h;
        h.FrameExtent = h.DataUsed = half;
        h.Data = packet.bytes.get();
        h.PresentationTime.Numerator = h.PresentationTime.Denominator = 1;
        auto ready = packet.op.hEvent;
        packet.op = {};
        packet.op.hEvent = ready;
        ResetEvent(ready);
        DWORD done = 0;
        if (!DeviceIoControl(pin, IOCTL_KS_WRITE_STREAM, nullptr, 0, &h, sizeof h, &done, &packet.op)) {
            DWORD error = GetLastError();
            if (error != ERROR_IO_PENDING) return HRESULT_FROM_WIN32(error);
        }
        packet.pending = true;
        next ^= 1;
        return S_OK;
    }
    HRESULT start() {
        previous = nullptr;
        next = 0;
        if (realtime) memset(buffer.BufferAddress, 0, buffer.ActualBufferSize);
        MemoryBarrier();
        HRESULT hr = state(KSSTATE_ACQUIRE);
        if (SUCCEEDED(hr)) hr = state(KSSTATE_PAUSE);
        if (SUCCEEDED(hr) && !realtime) {
            for (auto& packet : packets) {
                memset(packet.bytes.get(), 0, half);
                hr = submit();
                if (FAILED(hr)) break;
            }
        }
        if (SUCCEEDED(hr)) hr = state(KSSTATE_RUN);
        if (FAILED(hr)) stop();
        return hr;
    }
    HRESULT stop() {
        state(KSSTATE_PAUSE);
        HRESULT hr = state(KSSTATE_STOP);
        drain();
        return hr;
    }
    void drain() {
        for (auto& packet : packets) {
            if (!packet.pending) continue;
            CancelIoEx(pin, &packet.op);
            DWORD done = 0;
            GetOverlappedResult(pin, &packet.op, &done, TRUE);
            packet.pending = false;
        }
    }
    HRESULT writable(BYTE*& dest) {
        if (!realtime) {
            auto& packet = packets[next];
            DWORD done = 0;
            if (!GetOverlappedResult(pin, &packet.op, &done, FALSE)) return HRESULT_FROM_WIN32(GetLastError());
            packet.pending = false;
            dest = packet.bytes.get();
            return S_OK;
        }
        ULONG cursor = position ? *position : buffer.ActualBufferSize;
        if (cursor >= buffer.ActualBufferSize) {
            KSPROPERTY p{KSPROPSETID_Audio, KSPROPERTY_AUDIO_POSITION, KSPROPERTY_TYPE_GET};
            KSAUDIO_POSITION pos{};
            HRESULT hr = property(pin, io, &p, sizeof p, &pos, sizeof pos);
            if (FAILED(hr)) return hr;
            cursor = ULONG(pos.PlayOffset % buffer.ActualBufferSize);
        }
        dest = static_cast<BYTE*>(buffer.BufferAddress) + (cursor < half ? half : 0);
        if (previous == dest) return S_FALSE;
        previous = dest;
        return S_OK;
    }
    void close() {
        position = nullptr;
        drain();
        for (auto& packet : packets) {
            if (packet.op.hEvent) CloseHandle(packet.op.hEvent);
            packet = {};
        }
        if (registered) notify(KSPROPERTY_RTAUDIO_UNREGISTER_NOTIFICATION_EVENT);
        registered = false;
        if (pin != INVALID_HANDLE_VALUE) CloseHandle(pin);
        if (filter != INVALID_HANDLE_VALUE) CloseHandle(filter);
        pin = filter = INVALID_HANDLE_VALUE;
        if (io) CloseHandle(io);
        io = nullptr;
        buffer = {};
    }
};
