#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <cstdio>
#include <cstring>
#include <cwchar>

#ifdef OPENSCP_MOCK_DGVOODOO
// Exact 11 named exports at ordinals 1..11 matching dgVoodoo 2.87.6 x86 D3D9.dll.
// Return a valid COM vtable object so Windows apphelp SeComRouterHookObject shims
// can safely inspect IUnknown slots when testing under a SimCity.exe process name.
static HRESULT WINAPI MockQueryInterface(void*, REFIID, void** out) {
    if (out) *out = nullptr;
    return E_NOINTERFACE;
}
static ULONG WINAPI MockAddRef(void*) { return 1; }
static ULONG WINAPI MockRelease(void*) { return 0; }
static UINT WINAPI MockGetAdapterCount(void*) { return 0xD670u; }
static void* gMockD3D9Vtable[24] = {
    reinterpret_cast<void*>(MockQueryInterface),
    reinterpret_cast<void*>(MockAddRef),
    reinterpret_cast<void*>(MockRelease),
    nullptr,
    reinterpret_cast<void*>(MockGetAdapterCount),
};
struct MockComObject { void** vtable; };
static MockComObject gMockD3D9Object{gMockD3D9Vtable};
static MockComObject gMockD3D9ExObject{gMockD3D9Vtable};
extern "C" int WINAPI MockBeginEvent(D3DCOLOR, LPCWSTR) { return 77; }
extern "C" int WINAPI MockEndEvent() { return 78; }
extern "C" DWORD WINAPI MockGetStatus() { return 0xD6700D00u; }
extern "C" BOOL WINAPI MockQueryRepeatFrame() { return TRUE; }
extern "C" void WINAPI MockSetMarker(D3DCOLOR, LPCWSTR) {}
extern "C" void WINAPI MockSetOptions(DWORD) {}
extern "C" void WINAPI MockSetRegion(D3DCOLOR, LPCWSTR) {}
extern "C" void WINAPI MockDebugSetMute() {}
extern "C" IDirect3D9* WINAPI MockDirect3DCreate9(UINT version) {
    return version == D3D_SDK_VERSION ? reinterpret_cast<IDirect3D9*>(&gMockD3D9Object) : nullptr;
}
extern "C" HRESULT WINAPI MockDirect3DCreate9Ex(UINT version, IDirect3D9Ex** out) {
    if (!out || version != D3D_SDK_VERSION) return D3DERR_INVALIDCALL;
    *out = reinterpret_cast<IDirect3D9Ex*>(&gMockD3D9ExObject);
    return S_OK;
}
extern "C" void* WINAPI MockShaderValidatorCreate9() { return nullptr; }
#pragma comment(linker, "/EXPORT:D3DPERF_BeginEvent=_MockBeginEvent@8,@1")
#pragma comment(linker, "/EXPORT:D3DPERF_EndEvent=_MockEndEvent@0,@2")
#pragma comment(linker, "/EXPORT:D3DPERF_GetStatus=_MockGetStatus@0,@3")
#pragma comment(linker, "/EXPORT:D3DPERF_QueryRepeatFrame=_MockQueryRepeatFrame@0,@4")
#pragma comment(linker, "/EXPORT:D3DPERF_SetMarker=_MockSetMarker@8,@5")
#pragma comment(linker, "/EXPORT:D3DPERF_SetOptions=_MockSetOptions@4,@6")
#pragma comment(linker, "/EXPORT:D3DPERF_SetRegion=_MockSetRegion@8,@7")
#pragma comment(linker, "/EXPORT:DebugSetMute=_MockDebugSetMute@0,@8")
#pragma comment(linker, "/EXPORT:Direct3DCreate9=_MockDirect3DCreate9@4,@9")
#pragma comment(linker, "/EXPORT:Direct3DCreate9Ex=_MockDirect3DCreate9Ex@8,@10")
#pragma comment(linker, "/EXPORT:Direct3DShaderValidatorCreate9=_MockShaderValidatorCreate9@0,@11")
BOOL WINAPI DllMain(HINSTANCE, DWORD, LPVOID) { return TRUE; }
#else

#include "system_d3d9.h"
extern "C" bool authoredMapActive() { return false; }
extern "C" void mapDiagnostic(const char*) {}
#include "contour_device.h"

static IDirect3D9* WINAPI basic(UINT) { return nullptr; }
static HRESULT WINAPI basicEx(UINT, IDirect3D9Ex** out) {
    if (out) *out = nullptr;
    return S_OK;
}

static bool basicOnly() {
    FARPROC table[23]{};
    if (!system_d3d9::resolve(table, [](LPCSTR name) -> FARPROC {
        return !IS_INTRESOURCE(name) && !strcmp(name,"Direct3DCreate9")
            ? reinterpret_cast<FARPROC>(basic) : nullptr;
    })) return false;
    if (table[21] != reinterpret_cast<FARPROC>(basic) || table[22]) return false;
    reinterpret_cast<decltype(&D3DPERF_SetMarker)>(table[15])(0,L"test");
    return reinterpret_cast<decltype(&D3DPERF_BeginEvent)>(table[11])(0,L"test") == -1
        && reinterpret_cast<decltype(&D3DPERF_EndEvent)>(table[12])() == -1;
}

static bool externalProviderOrdinalSafety() {
    bool ordinalQueried = false;
    FARPROC table[23]{};
    const bool ok = system_d3d9::resolveExternal(table, [&](LPCSTR name) -> FARPROC {
        if (IS_INTRESOURCE(name)) {
            ordinalQueried = true;
            return reinterpret_cast<FARPROC>(static_cast<uintptr_t>(0xBAD00000u));
        }
        if (!strcmp(name, "Direct3DCreate9")) return reinterpret_cast<FARPROC>(basic);
        if (!strcmp(name, "Direct3DCreate9Ex")) return reinterpret_cast<FARPROC>(basicEx);
        return nullptr;
    });
    if (!ok || ordinalQueried) return false;
    for (unsigned i = 0; i < 23; ++i) if (!table[i]) return false;
    // Exercise every non-factory fallback slot to verify stdcall stack balance.
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[0])(1) != 0) return false;
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD, DWORD)>(table[1])(1, 2) != 0) return false;
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[2])(1) != 0) return false;
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[3])(1) != 0) return false;
    if (reinterpret_cast<IDirect3D9*(WINAPI*)(UINT, void*, UINT)>(table[4])(D3D_SDK_VERSION, nullptr, 0) != nullptr)
        return false;
    IDirect3D9Ex* ex = reinterpret_cast<IDirect3D9Ex*>(1);
    if (reinterpret_cast<HRESULT(WINAPI*)(UINT, void*, UINT, IDirect3D9Ex**)>(table[5])(D3D_SDK_VERSION, nullptr, 0, &ex)
            != D3DERR_NOTAVAILABLE || ex != nullptr)
        return false;
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[6])(1) != 0) return false;
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[7])(1) != 0) return false;
    if (reinterpret_cast<void*(WINAPI*)()>(table[8])() != nullptr) return false;
    reinterpret_cast<void(WINAPI*)(DWORD, DWORD, DWORD, DWORD, DWORD)>(table[9])(1, 2, 3, 4, 5);
    reinterpret_cast<void(WINAPI*)(DWORD, DWORD, DWORD, DWORD, DWORD)>(table[10])(1, 2, 3, 4, 5);
    if (reinterpret_cast<decltype(&D3DPERF_BeginEvent)>(table[11])(0, L"x") != -1) return false;
    if (reinterpret_cast<decltype(&D3DPERF_EndEvent)>(table[12])() != -1) return false;
    if (reinterpret_cast<decltype(&D3DPERF_GetStatus)>(table[13])() != 0) return false;
    if (reinterpret_cast<decltype(&D3DPERF_QueryRepeatFrame)>(table[14])() != FALSE) return false;
    reinterpret_cast<decltype(&D3DPERF_SetMarker)>(table[15])(0, L"x");
    reinterpret_cast<decltype(&D3DPERF_SetOptions)>(table[16])(0);
    reinterpret_cast<decltype(&D3DPERF_SetRegion)>(table[17])(0, L"x");
    if (reinterpret_cast<int(WINAPI*)()>(table[18])() != 0) return false;
    reinterpret_cast<void(WINAPI*)()>(table[19])();
    if (reinterpret_cast<DWORD(WINAPI*)(DWORD)>(table[20])(1) != 0) return false;
    return true;
}

static unsigned gDevice9Calls, gDevice9ExCalls, gSetShaderA, gSetShaderB;
static void* gDeviceVtableA[110]{};
static void* gDeviceVtableB[110]{};
struct FakeDevice { void** vtable; };
static FakeDevice gFakeDevA{gDeviceVtableA};
static FakeDevice gFakeDevB{gDeviceVtableB};

static HRESULT WINAPI fakeCreateShaderA(IDirect3DDevice9*, const DWORD*, IDirect3DPixelShader9**) { return E_NOTIMPL; }
static HRESULT WINAPI fakeCreateShaderB(IDirect3DDevice9*, const DWORD*, IDirect3DPixelShader9**) { return E_NOTIMPL; }
static HRESULT WINAPI fakeSetShaderA(IDirect3DDevice9*, IDirect3DPixelShader9*) { ++gSetShaderA; return S_OK; }
static HRESULT WINAPI fakeSetShaderB(IDirect3DDevice9*, IDirect3DPixelShader9*) { ++gSetShaderB; return S_OK; }

static HRESULT WINAPI fakeCreateDevice9(IDirect3D9*, UINT, D3DDEVTYPE, HWND, DWORD,
                                        D3DPRESENT_PARAMETERS*, IDirect3DDevice9** out) {
    ++gDevice9Calls;
    *out = reinterpret_cast<IDirect3DDevice9*>(&gFakeDevA);
    return S_OK;
}
static HRESULT WINAPI fakeCreateDevice9Ex(IDirect3D9Ex*, UINT, D3DDEVTYPE, HWND, DWORD,
                                          D3DPRESENT_PARAMETERS*, D3DDISPLAYMODEEX*,
                                          IDirect3DDevice9Ex** out) {
    ++gDevice9ExCalls;
    *out = reinterpret_cast<IDirect3DDevice9Ex*>(&gFakeDevB);
    return S_OK;
}

static bool multiVtableContourDispatch() {
    void* factoryVtableA[22]{};
    void* factoryVtableB[22]{};
    factoryVtableA[16] = reinterpret_cast<void*>(fakeCreateDevice9);
    factoryVtableB[20] = reinterpret_cast<void*>(fakeCreateDevice9Ex);
    gDeviceVtableA[106] = reinterpret_cast<void*>(fakeCreateShaderA);
    gDeviceVtableA[107] = reinterpret_cast<void*>(fakeSetShaderA);
    gDeviceVtableB[106] = reinterpret_cast<void*>(fakeCreateShaderB);
    gDeviceVtableB[107] = reinterpret_cast<void*>(fakeSetShaderB);

    struct FakeFactory { void** vtable; } facA{factoryVtableA}, facB{factoryVtableB};
    contour::bind(&facA, 16, contour::createDevice, contour::originalDevice);
    contour::bind(&facB, 20, contour::createDeviceEx, contour::originalDeviceEx);

    IDirect3DDevice9* devA = nullptr;
    IDirect3DDevice9Ex* devB = nullptr;
    if (FAILED(reinterpret_cast<contour::CreateDevice>(factoryVtableA[16])(
            reinterpret_cast<IDirect3D9*>(&facA), 0, D3DDEVTYPE_HAL, nullptr, 0, nullptr, &devA)))
        return false;
    if (FAILED(reinterpret_cast<contour::CreateDeviceEx>(factoryVtableB[20])(
            reinterpret_cast<IDirect3D9Ex*>(&facB), 0, D3DDEVTYPE_HAL, nullptr, 0, nullptr, nullptr, &devB)))
        return false;
    if (gDevice9Calls != 1 || gDevice9ExCalls != 1 || !devA || !devB) return false;
    if (gDeviceVtableA[107] == reinterpret_cast<void*>(fakeSetShaderA) ||
        gDeviceVtableB[107] == reinterpret_cast<void*>(fakeSetShaderB))
        return false;
    if (FAILED(reinterpret_cast<contour::SetShader>(gDeviceVtableA[107])(devA, nullptr))) return false;
    if (FAILED(reinterpret_cast<contour::SetShader>(gDeviceVtableB[107])(
            reinterpret_cast<IDirect3DDevice9*>(devB), nullptr))) return false;
    return gSetShaderA == 1 && gSetShaderB == 1;
}

static int runChainChild(const wchar_t* dllPath) {
    HMODULE module = LoadLibraryW(dllPath);
    if (!module) { printf("chain LoadLibrary failed: %lu\n", GetLastError()); return 11; }
    auto getStatus = reinterpret_cast<DWORD(WINAPI*)()>(GetProcAddress(module, "D3DPERF_GetStatus"));
    auto beginEv = reinterpret_cast<int(WINAPI*)(D3DCOLOR, LPCWSTR)>(GetProcAddress(module, "D3DPERF_BeginEvent"));
    auto shim = reinterpret_cast<DWORD(WINAPI*)(DWORD)>(
        GetProcAddress(module, "Direct3D9EnableMaximizedWindowedModeShim"));
    auto create9 = reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(GetProcAddress(module, "Direct3DCreate9"));
    auto create9Ex = reinterpret_cast<HRESULT(WINAPI*)(UINT, IDirect3D9Ex**)>(
        GetProcAddress(module, "Direct3DCreate9Ex"));
    if (!getStatus || !beginEv || !shim || !create9 || !create9Ex) return 12;
    if (getStatus() != 0xD6700D00u || beginEv(0, L"chain") != 77) return 13;
    // Windows 10/11 appcompat calls ordinal 36 even when dgVoodoo omits it.
    if (shim(1) != 0) return 14;
    IDirect3D9* d3d = create9(D3D_SDK_VERSION);
    if (!d3d || d3d->GetAdapterCount() != 0xD670u) return 15;
    d3d->Release();
    IDirect3D9Ex* ex = nullptr;
    if (FAILED(create9Ex(D3D_SDK_VERSION, &ex)) || !ex || ex->GetAdapterCount() != 0xD670u)
        return 16;
    ex->Release();
    return 0;
}

static int runCycleChild(const wchar_t* dllPath) {
    HMODULE module = LoadLibraryW(dllPath);
    if (!module) { printf("cycle LoadLibrary failed: %lu\n", GetLastError()); return 21; }
    auto create9 = reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(GetProcAddress(module, "Direct3DCreate9"));
    if (!create9) return 22;
    IDirect3D9* object = create9(D3D_SDK_VERSION);
    if (!object) return 23;
    object->Release();
    return 0;
}

static bool spawnSelfCheck(const wchar_t* selfExe, const wchar_t* flag, const wchar_t* targetDll) {
    wchar_t cmd[MAX_PATH * 3]{};
    swprintf_s(cmd, L"\"%s\" %s \"%s\"", selfExe, flag, targetDll);
    STARTUPINFOW si{sizeof(si)};
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(selfExe, cmd, nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) return false;
    WaitForSingleObject(pi.hProcess, 15000);
    DWORD exitCode = 1;
    GetExitCodeProcess(pi.hProcess, &exitCode);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return exitCode == 0;
}

static bool verifyIsolatedScenarios(const wchar_t* dllPath) {
    wchar_t selfExe[MAX_PATH]{};
    if (!GetModuleFileNameW(nullptr, selfExe, MAX_PATH)) return false;
    wchar_t tempBase[MAX_PATH]{};
    if (!GetTempPathW(MAX_PATH, tempBase)) return false;

    wchar_t cycleDir[MAX_PATH]{};
    swprintf_s(cycleDir, L"%sopenscp-proxy-cycle-%lu", tempBase, GetCurrentProcessId());
    CreateDirectoryW(cycleDir, nullptr);
    wchar_t cycleDll[MAX_PATH]{}, cycleBackend[MAX_PATH]{};
    swprintf_s(cycleDll, L"%s\\d3d9.dll", cycleDir);
    swprintf_s(cycleBackend, L"%s\\OpenSCP-d3d9-backend.dll", cycleDir);
    const bool copiedCycle = CopyFileW(dllPath, cycleDll, FALSE) && CopyFileW(dllPath, cycleBackend, FALSE);
    const bool cycleOk = copiedCycle && spawnSelfCheck(selfExe, L"--cycle-test", cycleDll);
    DeleteFileW(cycleBackend);
    DeleteFileW(cycleDll);
    RemoveDirectoryW(cycleDir);
    if (!cycleOk) { puts("Recursive backend self-cycle check failed"); return false; }

    wchar_t mockSrc[MAX_PATH]{};
    wcscpy_s(mockSrc, selfExe);
    wchar_t* slash = wcsrchr(mockSrc, L'\\');
    if (slash) wcscpy_s(slash + 1, MAX_PATH - size_t(slash + 1 - mockSrc), L"mock-dgvoodoo.dll");
    if (slash && GetFileAttributesW(mockSrc) != INVALID_FILE_ATTRIBUTES) {
        wchar_t chainDir[MAX_PATH]{};
        swprintf_s(chainDir, L"%sopenscp-proxy-chain-%lu", tempBase, GetCurrentProcessId());
        CreateDirectoryW(chainDir, nullptr);
        wchar_t chainDll[MAX_PATH]{}, chainBackend[MAX_PATH]{};
        swprintf_s(chainDll, L"%s\\d3d9.dll", chainDir);
        swprintf_s(chainBackend, L"%s\\OpenSCP-d3d9-backend.dll", chainDir);
        const bool copiedChain = CopyFileW(dllPath, chainDll, FALSE) && CopyFileW(mockSrc, chainBackend, FALSE);
        const bool chainOk = copiedChain && spawnSelfCheck(selfExe, L"--chain-test", chainDll);
        DeleteFileW(chainBackend);
        DeleteFileW(chainDll);
        RemoveDirectoryW(chainDir);
        if (!chainOk) { puts("External dgVoodoo-layout backend chain check failed"); return false; }
    }
    return true;
}

int wmain(int argc,wchar_t** argv) {
    if (argc == 3 && !wcscmp(argv[1], L"--chain-test")) return runChainChild(argv[2]);
    if (argc == 3 && !wcscmp(argv[1], L"--cycle-test")) return runCycleChild(argv[2]);
    if(!basicOnly())return 6;
    if(!externalProviderOrdinalSafety())return 7;
    if(!multiVtableContourDispatch())return 8;
    if(argc!=2)return 1;
    if(!verifyIsolatedScenarios(argv[1]))return 9;
    HMODULE module=LoadLibraryW(argv[1]);if(!module){printf("LoadLibrary failed: %lu\n",GetLastError());return 2;}
    for(unsigned i=16;i<=38;i++)if(!GetProcAddress(module,MAKEINTRESOURCEA(i))){printf("Missing ordinal: %u\n",i);return 3;}
    auto status=reinterpret_cast<DWORD(WINAPI*)()>(GetProcAddress(module,"D3DPERF_GetStatus"));
    auto create=reinterpret_cast<IDirect3D9*(WINAPI*)(UINT)>(GetProcAddress(module,"Direct3DCreate9"));
    if(!status||!create)return 4;
    status();IDirect3D9* object=create(D3D_SDK_VERSION);if(!object){puts("D3D9 factory unavailable");return 5;}
    object->Release();puts("PASS: all 23 exports, system forwarding, dgVoodoo backend chaining, recursive cycle guard, Direct3DCreate9/Ex");
    return 0;
}
#endif
