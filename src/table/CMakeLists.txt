add_subdirectory(settings)

add_files(
    airporttile_ids.h
    animcursors.h
    autorail.h
    bridge_land.h
    build_industry.h
    clear_land.h
    control_codes.h
    elrail_data.h
    heightmap_colours.h
    industry_land.h
    landscape_sprite.h
    newgrf_debug_data.h
    object_land.h
    palette_convert.h
    palettes.h
    road_land.h
    signal_data.h
    sprites.h
    station_land.h
    strgen_tables.h
    string_colours.h
    town_land.h
    track_data.h
    track_land.h
    train_sprites.h
    tree_land.h
    unicode.h
    water_land.h
)

add_files(
    opengl_shader.h
    CONDITION OPENGL_FOUND
)
