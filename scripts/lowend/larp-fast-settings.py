# Sets larp's settings.ini to the fastest values for this PC (i7-4770, RTX 3050 8 GB in a
# PCIe 2.0 x4 slot, 16 GB): fewer draws (the CPU is the limit), smaller render, lighter textures.
# Keeps every comment; saves the old file as settings.ini.before-fast first.
# Usage: python -I larp-fast-settings.py <settings.ini>
import re, shutil, sys

FAST = {
    # picture
    'resolution': '1920x1080',
    'upscaler': 'dlss',
    'upscaler_mode': 'ultra performance',
    'frame_generation': '2x',
    # full detail: '1 level down' blurred everything; the pool (stream_budget 6236) caps the card's memory
    'texture_detail': 'default',
    'motion_blur': 'off',
    'nvapi_cvv': 'off',
    'reflex': 'default',  # boost makes shapes flicker (larpcity/larp#1708)
    # fewer draws
    'lod_scale': '0.5',  # less geometry: the heaviest card work is mesh draws
    'grass_lod': '0.25',
    'small_cull_threshold': '4',
    'vehicle_hd_count': '1',
    'tree_quality': 'low',
    'tree_tessellation_enabled': 'off',
    'tessellation': 'low',
    'directional_shadow_quality': 'low',
    'local_shadow_quality': 'low',
    'shadow_grass_shadows': 'low',
    'shadow_soft_shadows': 'low',
    'shadow_long_shadows': 'off',
    'shadow_particle_shadows': 'off',
    'shadow_alpha_tinted_shadows': 'off',
    'shadow_alpha_shadow_quality': 'low',
    'directional_screen_space_shadow_quality': '0',
    'world_height_shadow_quality': '0',
    # lighter card work
    'global_illumination_quality': 'low',
    'reflection_quality': 'low',
    'mirror_quality': 'low',
    'volumetrics_quality': 'low',
    'volumetrics_lighting_quality': 'low',
    'water_quality': 'low',
    'water_simulation_quality': 'low',
    'water_reflection_ssr': 'off',
    'water_lighting_quality': 'low',
    'water_surface_wave_sim_quality': 'low',
    'water_tessellation_quality': 'low',
    'water_reflection_res_x': '256',
    'water_reflection_res_y': '128',
    # from a low-end pack for a 6 GB RTX 3050
    'map_msaa': 'off',
    'lens_flares_screen_res_div_exponent': '4',
    'timecycle_quality': 'low',
    'imposter_quality': 'low',
    'volumetrics_raymarch_resolution_unclamped': 'off',
    'decoration_resolution_shift': '2',
    'lighting_quality': 'medium',
    'particle_quality': 'low',
    'bvh_quality': 'low',
    'rt_directional_shadows': 'low',
    'rt_local_shadows': 'low',
    'rt_dynamic_shadows': 'off',
    'rt_lod_light_shadows': 'off',
    'ssro_sample_count': '1',
    'deepsurface_quality': 'low',
    'hair_simulation_quality': 'low',
    'fur_display_quality': 'low',
    'subsurface_scatter_quality': 'low',
    'pom_quality': 'low',
    'decal_quality': 'low',
    'alpha_transmission': 'low',
}

path = sys.argv[1]
raw = open(path, 'rb').read()
nl = b'\r\n' if b'\r\n' in raw else b'\n'
lines = raw.decode('utf-8-sig').splitlines()
found = set()
for i, line in enumerate(lines):
    m = re.match(r'^([a-z_0-9]+) = ', line)
    if m and m.group(1) in FAST:
        lines[i] = f'{m.group(1)} = {FAST[m.group(1)]}'
        found.add(m.group(1))
missing = sorted(set(FAST) - found)
assert not missing, f'keys not in {path}: {missing}'
import os
if not os.path.exists(path + '.before-fast'):  # keep the first, original backup
    shutil.copyfile(path, path + '.before-fast')
open(path, 'wb').write(nl.join(l.encode() for l in lines) + nl)
print(f'{len(found)} settings set in {path}; old file kept as {path}.before-fast')
