#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include "contour_device.h"
#include <cstdio>
#include <fcntl.h>
#include <io.h>
#include <vector>

extern "C" void mapDiagnostic(const char* message) { puts(message); }
static bool selected;
extern "C" bool authoredMapActive() { return selected; }

int main() {
    _setmode(_fileno(stdin), _O_BINARY);
    auto factory = Direct3DCreate9(D3D_SDK_VERSION);
    if (!factory) return 1;
    contour::bind(factory, 16, contour::createDevice, contour::originalDevice);
    D3DPRESENT_PARAMETERS pp{};
    pp.Windowed = TRUE;
    pp.BackBufferWidth = pp.BackBufferHeight = 1;
    pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow = GetDesktopWindow();
    IDirect3DDevice9* device = nullptr;
    if (FAILED(factory->CreateDevice(0, D3DDEVTYPE_HAL, pp.hDeviceWindow,
        D3DCREATE_HARDWARE_VERTEXPROCESSING, &pp, &device))) return 2;
    int count = 0;
    DWORD lengths[2];
    while (fread(lengths, sizeof(DWORD), 2, stdin) == 2) {
        ++count;
        std::vector<DWORD> before(lengths[0]), after(lengths[1]);
        for (auto* v : {&before, &after})
            if (fread(v->data(), sizeof(DWORD), v->size(), stdin) != v->size()) return 4;
        DWORD scratch[contour::SHADER_WORDS];
        if (after.size() > contour::SHADER_WORDS ||
            !contour::rewrite(before.data(), scratch) ||
            memcmp(scratch, after.data(), after.size() * sizeof(DWORD)) != 0) return 14;
        if (contour::rewrite(after.data(), scratch)) return 5;
        IDirect3DPixelShader9* shader = nullptr;
        if (FAILED(device->CreatePixelShader(before.data(), &shader))) return 6;
        for (int miss = 0; miss < 2; ++miss) {
            // Simulate a pre-existing D3D object missing from the creation cache.
            if (miss) contour::evictCreationCache();
            IDirect3DPixelShader9* cachedTwin = nullptr;
            for (bool enabled : {false, true, false, true, false}) {
                selected = enabled;
                if (FAILED(device->SetPixelShader(shader))) return 9;
                IDirect3DPixelShader9* bound = nullptr;
                if (FAILED(device->GetPixelShader(&bound)) || !bound) return 10;
                if (!enabled && bound != shader) return 11;
                if (enabled) {
                    if (!cachedTwin) cachedTwin = bound;
                    else if (bound != cachedTwin) return 13;
                }
                const auto& expected = enabled ? after : before;
                UINT required = 0; if (FAILED(bound->GetFunction(nullptr, &required)) || required != expected.size()*4) return 12;
                std::vector<DWORD> actual(expected.size());
                UINT size = UINT(actual.size()*4);
                if (FAILED(bound->GetFunction(actual.data(), &size)) || actual != expected) return 7;
                bound->Release();
            }
        }
        device->SetPixelShader(nullptr);
        shader->Release();
        before[before.size()-2] ^= 1;
        if (contour::rewrite(before.data(), scratch)) return 8;
    }
    if (count < 16) return 3;
    device->Release();
    factory->Release();
    printf("PASS: %d D3D9 variants switched stock/8K/stock with cached twin reuse and exact bytecode, altered and repeated inputs rejected\n", count);
}
