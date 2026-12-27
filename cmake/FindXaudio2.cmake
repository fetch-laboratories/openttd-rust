# Autodetect if xaudio2 can be used, and the name of its library in this SDK (XAUDIO2_DLL).

# A build directory from before the name was read has the first result alone.
if(NOT DEFINED XAUDIO2_FOUND OR (XAUDIO2_FOUND AND NOT XAUDIO2_DLL))
    message(STATUS "Performing Test XAUDIO2_FOUND")
    file(WRITE "${CMAKE_BINARY_DIR}/CMakeFiles/xaudio2/xaudio2.cpp" [=[
#include <cstdio>
#include <windows.h>

#undef NTDDI_VERSION
#undef _WIN32_WINNT

#define NTDDI_VERSION    NTDDI_WIN8
#define _WIN32_WINNT     _WIN32_WINNT_WIN8

#include <xaudio2.h>
int main() { printf("%s", XAUDIO2_DLL_A); return 0; }
]=])
    try_run(XAUDIO2_EXIT XAUDIO2_COMPILED
        "${CMAKE_BINARY_DIR}/CMakeFiles/xaudio2" "${CMAKE_BINARY_DIR}/CMakeFiles/xaudio2/xaudio2.cpp"
        COMPILE_OUTPUT_VARIABLE XAUDIO2_COMPILE_OUTPUT
        RUN_OUTPUT_VARIABLE XAUDIO2_RUN_OUTPUT)
    if(XAUDIO2_COMPILED)
        if(NOT XAUDIO2_EXIT EQUAL 0 OR NOT XAUDIO2_RUN_OUTPUT MATCHES "^[A-Za-z0-9_]+\\.dll$")
            message(FATAL_ERROR "Cannot read XAUDIO2_DLL_A: exit ${XAUDIO2_EXIT}, output '${XAUDIO2_RUN_OUTPUT}'")
        endif()
        message(STATUS "Performing Test XAUDIO2_FOUND - Success (${XAUDIO2_RUN_OUTPUT})")
        set(XAUDIO2_FOUND 1 CACHE INTERNAL "Test XAUDIO2_FOUND")
        set(XAUDIO2_DLL "${XAUDIO2_RUN_OUTPUT}" CACHE INTERNAL "The library of XAudio2")
    else()
        message(STATUS "Performing Test XAUDIO2_FOUND - Failed")
        set(XAUDIO2_FOUND "" CACHE INTERNAL "Test XAUDIO2_FOUND")
    endif()
    unset(XAUDIO2_EXIT CACHE)
    unset(XAUDIO2_COMPILED CACHE)
endif()
