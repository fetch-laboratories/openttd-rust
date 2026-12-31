add_files(
    control_codes.h
    heightmap_colours.h
    newgrf_debug_data.h
    signal_data.h
    sprites.h
    track_data.h
    tree_land.h
)

add_files(
    opengl_shader.h
    CONDITION OPENGL_FOUND
)
