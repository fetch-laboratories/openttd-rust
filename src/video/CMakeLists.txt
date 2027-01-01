if(NOT OPTION_DEDICATED)
    add_files(
        allegro_v.cpp
        allegro_v.h
        CONDITION Allegro_FOUND
    )
endif()

add_files(
    video_driver.cpp
    video_driver.hpp
)
