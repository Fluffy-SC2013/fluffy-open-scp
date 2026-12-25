#pragma once
// EA 473CA0 matches the physical size exactly. 473F4B has already
// set the logical size for the ring, so we can select an existing larger
// allocation without changing offsets, wrap, lock flags or upload length.
namespace vertexPool {
struct Entry {
    void* buffer;
    unsigned bytes, busy;
    void* owner;
    Entry* next;
};
static_assert(sizeof(Entry)==20 && offsetof(Entry,next)==16);
static unsigned request(const Entry* p,unsigned bytes){
    unsigned best=0;
    for(;p;p=p->next){
        if(p->busy)continue;
        // During release/restore or after a failed allocation, let the
        // original allocator handle the entire list without any changes.
        if(!p->buffer || p->owner || p->bytes==bytes)return bytes;
        if(p->bytes>bytes && (!best || p->bytes<best))best=p->bytes;
    }
    return best?best:bytes;
}
}
