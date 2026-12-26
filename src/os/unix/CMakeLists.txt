add_files(
    unix.cpp
    CONDITION UNIX
)

if(UNIX)
    target_sources(openttd PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/unix_main.cpp)
endif()
