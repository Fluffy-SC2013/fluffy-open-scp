#pragma once
#include <atomic>
// Shared by the EA scene owner and the existing D3D9 forwarding path.
// Odd generations disable cached scene results until a successful reset.
// No resource or D3D pointer is transferred between the two modules.
namespace sceneDevice {
inline std::atomic<unsigned> generation{0};
inline unsigned current(){return generation.load(std::memory_order_acquire);}
inline void lost(){generation.fetch_or(1u,std::memory_order_acq_rel);}
inline void restored(){
    unsigned prior=current();
    if(prior&1)generation.compare_exchange_strong(prior,prior+1,std::memory_order_acq_rel);
}
}
