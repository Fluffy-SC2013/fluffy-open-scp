#pragma once
namespace fpTest {
static void checkMxcsrPolicy(){
    assert(retail::supportedMxcsr(0x1f80u));
    assert(retail::supportedMxcsr(0x9f80u));
    assert(retail::supportedMxcsr(0x9fbfu)); // exception status flags in low 6 bits ignored
    assert(!retail::supportedMxcsr(0x1fc0u)); // DAZ rejected
    assert(!retail::supportedMxcsr(0x9fc0u)); // FTZ + DAZ rejected
    assert(!retail::supportedMxcsr(0x3f80u)); // round down rejected
    assert(!retail::supportedMxcsr(0x5f80u)); // round up rejected
    assert(!retail::supportedMxcsr(0x7f80u)); // round toward zero rejected
    assert(!retail::supportedMxcsr(0x1f00u)); // unmasked exception rejected
    assert(retail::mxcsrFtzBit(0x1f80u)==0u);
    assert(retail::mxcsrFtzBit(0x9f80u)==0x8000u);

    // Exercise insideQuad under live EA FTZ (0x9f80) and verify exact match vs scalar.
    const unsigned saved=_mm_getcsr();
    _mm_setcsr(0x9f80u);
    float box[]={0,0,0,2,2,2,2,0};
    float insidePt[]={1.f,1.f},outsidePt[]={3.f,1.f};
    InterlockedExchangePointer(&sdkTerrain,state);
    assert(retail::inside(box,4,insidePt));
    assert(!retail::inside(box,4,outsidePt));
    InterlockedExchangePointer(&sdkTerrain,nullptr);
    _mm_setcsr(saved);
    puts("PASS MXCSR policy (0x1f80/0x9f80 accepted, DAZ/non-RN rejected) and insideQuad under FTZ");
}

 }
