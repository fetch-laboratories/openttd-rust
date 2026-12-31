if(NOT OPTION_DEDICATED)
    add_files(
        dmusic.cpp
        dmusic.h
        win32_m.cpp
        win32_m.h
        CONDITION WIN32
    )

    add_files(
        midi.h
        midifile.hpp
    )
endif()

add_files(
    music_driver.hpp
)
