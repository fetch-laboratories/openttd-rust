add_files(
    native_fontcache.cpp
    truetypefontcache.h
    CONDITION WIN32 OR APPLE
)

add_files(
    spritefontcache.h
)
