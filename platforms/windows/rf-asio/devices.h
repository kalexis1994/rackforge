#pragma once
#include <mmdeviceapi.h>
#include <functiondiscoverykeys_devpkey.h>
#include <wrl/client.h>
#include <cstdio>

using Microsoft::WRL::ComPtr;
inline HRESULT enumerator(ComPtr<IMMDeviceEnumerator>& devices) {
    return CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                            IID_PPV_ARGS(&devices));
}
#include <devicetopology.h>
inline HRESULT topologyId(IMMDevice* device, wchar_t** id) {
    ComPtr<IDeviceTopology> topology;
    ComPtr<IConnector> connector;
    HRESULT hr = device->Activate(__uuidof(IDeviceTopology), CLSCTX_ALL, nullptr,
                                  reinterpret_cast<void**>(topology.GetAddressOf()));
    if (SUCCEEDED(hr)) hr = topology->GetConnector(0, &connector);
    if (SUCCEEDED(hr)) hr = connector->GetDeviceIdConnectedTo(id);
    return hr;
}


inline HRESULT listDevices() {
    ComPtr<IMMDeviceEnumerator> devices;
    HRESULT hr = enumerator(devices);
    if (FAILED(hr)) return hr;
    ComPtr<IMMDeviceCollection> outputs;
    hr = devices->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &outputs);
    if (FAILED(hr)) return hr;
    ComPtr<IMMDevice> def;
    wchar_t* defaultId = nullptr;
    if (SUCCEEDED(devices->GetDefaultAudioEndpoint(eRender, eMultimedia, &def)))
        def->GetId(&defaultId);
    UINT count = 0;
    hr = outputs->GetCount(&count);
    for (UINT i = 0; i < count; ++i) {
        ComPtr<IMMDevice> device;
        ComPtr<IPropertyStore> properties;
        wchar_t* id = nullptr;
        PROPVARIANT name{};
        if (FAILED(outputs->Item(i, &device)) || FAILED(device->GetId(&id))) continue;
        if (SUCCEEDED(device->OpenPropertyStore(STGM_READ, &properties)))
            properties->GetValue(PKEY_Device_FriendlyName, &name);
        printf("%c %ls\n  %ls\n", defaultId && !_wcsicmp(defaultId, id) ? '*' : ' ',
               name.vt == VT_LPWSTR ? name.pwszVal : L"?", id);
        PropVariantClear(&name);
        CoTaskMemFree(id);
    }
    CoTaskMemFree(defaultId);
    return hr;
}
