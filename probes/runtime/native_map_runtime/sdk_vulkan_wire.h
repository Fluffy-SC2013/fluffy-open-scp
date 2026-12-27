#pragma once
#include <windows.h>
#include <cstddef>
#include <cstdint>

// One immutable surface description and one outstanding submission. All
// pixel data stays in the D3D12 heap. No addresses or C++ objects cross ABI.
namespace city_vk {
constexpr DWORD wireVersion=0x564B0001;
struct alignas(8) Wire {
    DWORD version,width,height,pitch;
    UINT64 adapter,bytes;
    float white,peak; // zero for SDR
    volatile LONG status,stop; // 0 starting, 1 ready, negative failure
    UINT64 wait;
    DWORD split,reserved;
};
static_assert(sizeof(Wire)==64 && offsetof(Wire,wait)==48);
}
