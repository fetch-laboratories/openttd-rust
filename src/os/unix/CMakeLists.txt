add_files(
    crashlog_unix.cpp
    survey_unix.cpp
    library_loader_unix.cpp
    unix.cpp
    CONDITION UNIX
)

if(UNIX)
    target_sources(openttd PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/unix_main.cpp)
endif()
