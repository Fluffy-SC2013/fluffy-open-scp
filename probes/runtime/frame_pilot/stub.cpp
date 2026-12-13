// Test host only. No retail bootstrap in the standalone device exercise.
#include <cstdio>
extern "C" void bootstrap() {}
extern "C" bool contourEnabled=true;
extern "C" bool authoredMapActive(){return true;}
extern "C" void mapDiagnostic(const char* message){puts(message);}
