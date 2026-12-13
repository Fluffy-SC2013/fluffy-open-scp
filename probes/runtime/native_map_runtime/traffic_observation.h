// Diagnostic only: retain the original vehicle attachment return value and writes.
// Layout is checked against the captured x86 AttachSinkToRoad caller.
static void* trafficOriginal;
static volatile LONG trafficObservations;
static bool __fastcall observeTraffic(void* self,void*,int sink,int capacity,
                                     Byte* info,Byte* pool,int index) {
    using Attach=bool(__thiscall*)(void*,int,int,Byte*,Byte*,int);
    const bool record=active && InterlockedIncrement(&trafficObservations)<=128;
    float position[3]={},radius=0;
    if(record){memcpy(position,info+12,sizeof(position));memcpy(&radius,pool+0x84,4);}
    bool result=reinterpret_cast<Attach>(trafficOriginal)(self,sink,capacity,info,pool,index);
    if(record) {
        char line[256];
        sprintf_s(line,"traffic: sink=%d capacity=%d xyz=%.3f,%.3f,%.3f radius=%.3f attached=%d segment=%d",
                  sink,capacity,position[0],position[1],position[2],radius,int(result),int(static_cast<int16_t>(word(info)&0xffff)));
        log(line);
    }
    return result;
}
static void prepareTrafficObservation() {
    Byte* entry=unique("83 EC 54 53 8B 5C 24 68 D9 83 84 00 00 00 55 56 57 8B 7C 24 70 6A 01 6A 00 6A 00 8D 43 38","traffic.attach");
    expect(entry+0x3f,{0xe8});expect(entry+0x44,{0x84,0xc0,0x0f,0x84});
    expect(target(entry+0x3f),{0x8b,0x81,0x08,0x10,0x00,0x00,0x3b,0x81,0x0c,0x10,0x00,0x00});
    trafficOriginal=trampoline(entry,8);
    patch(entry,8,reinterpret_cast<Byte*>(observeTraffic));
}
