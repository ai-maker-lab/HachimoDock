# [Input] ESP-IDF component sources, build identity, and canonical PC built-in component JSON.
# [Output] P4 runtime with a bounded 29-component bootstrap and cached native launcher artwork.
# [Pos] ESP32-P4 main firmware component build definition.
# [Sync] If this file changes, update `firmware/.folder.md` and `protocol.md`.

set(ble_desktop_source "pet_p4_ble_disabled.c")
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{HACHIMI_BLE_DESKTOP}" STREQUAL "1" AND CONFIG_BT_NIMBLE_ENABLED)
  set(ble_desktop_source "pet_p4_ble.c")
endif()

if("$ENV{PET_P4_LCD_PANEL_AUTO}" STREQUAL "1")
  set(panel_touch_source "pet_p4_cst328.c" "pet_p4_cst3530.c" "pet_p4_touch_st7123.c")
endif()

if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  set(settings_requires esp_wifi esp_event esp_netif esp-tls protocomm efuse esp_hw_support bootloader_support mqtt esp_http_client espressif__esp_audio_codec)
  set(settings_sources
    "pet_p4_system_settings.c"
    "pet_p4_community.c"
    "pet_p4_community_profile.c"
    "pet_p4_community_crypto.c"
    "pet_p4_device_wifi.c"
    "pet_p4_wifi_clock.c"
    "pet_p4_lan.c"
    "pet_p4_wifi_data.c"
    "pet_p4_live_tls.c"
    "pet_component_network.c"
    "pet_component_network_device.c"
    "pet_component_usb_tunnel.c"
    "pet_p4_private_feed.c"
    "pet_p4_mqtt_feed.c"
    "pet_p4_wifi_data_cache.c"
    "pet_p4_wifi_data_sources.c"
    "pet_p4_radio.c"
  )
  if(CONFIG_BT_NIMBLE_ENABLED)
    list(APPEND settings_requires bt)
    list(APPEND settings_sources "ble_budget_probe.c" "pet_p4_ble_accessory.c")
  endif()
elseif("$ENV{PET_P4_USB_NETWORK}" STREQUAL "1")
  set(settings_requires esp_netif esp-tls efuse esp_hw_support bootloader_support mqtt esp_http_client)
  set(settings_sources "pet_component_network.c" "pet_component_network_device.c"
    "pet_component_usb_tunnel.c" "pet_p4_private_feed.c"
    "pet_p4_wifi_data.c" "pet_p4_wifi_data_cache.c" "pet_p4_wifi_data_sources.c"
    "pet_p4_live_tls.c" "pet_p4_mqtt_feed.c")
endif()

# The SDK's tinyH264 fragment targets the vendor archive by basename. Wi-Fi 6
# links a private SIMD-safe archive, so opt in to a smaller mapping for v3.
set(pet_h264_ldfragments)
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v3"
    AND CONFIG_ESP_H264_DECODER_IRAM)
  set(pet_h264_ldfragments "pet_p4_h264_simd.lf")
endif()

idf_component_register(
  SRCS
    "pet_p4_main.c"
    "pet_p4_sleep_schedule.c"
    "pet_p4_boot_target.c"
    "pet_p4_validators.c"
    "pet_component_vault.c"
    ${settings_sources}
    "pet_p4_wasm_trial.c"
    "pet_p4_lcd.c"
    "pet_p4_assets.c"
    "pet_p4_audio.c"
    "pet_p4_audio_patch.c"
    "pet_p4_instrument_core.c"
    "pet_p4_sfx_core.c"
    "pet_p4_component_events.c"
    "pet_p4_component_ext.c"
    "pet_p4_component_media.c"
    "pet_p4_system_cues.c"
    "pet_p4_cue_packed.c"
    "pet_p4_audio_frontend.c"
    "pet_p4_behavior.c"
    "pet_p4_conversation.c"
    "pet_p4_diagnostics.c"
    "pet_p4_reset_record.c"
    "pet_p4_reset_phase.c"
    "pet_p4_reset_cost.c"
    "pet_p4_boot_trace.c"
    "pet_p4_boot_dma.c"
    "pet_p4_flash_phase.c"
    "pet_p4_native_panic.c"
    "pet_p4_wdt_deadlock.c"
    # MiSans16/32 share the original license; see licenses/MiSans-Font-License-Agreement.pdf
    # and licenses/MiSans-Embedded-Fonts-NOTICE.txt at the repository root.
    "pet_p4_font_cn.c"
    "pet_p4_shared_font.c"
    "pet_p4_font_cn_32.c"
    "pet_p4_font_bitmap.c"
    "pet_p4_bubble_pixels.c"
    "pet_p4_game.c"
    "pet_p4_side_scene.c"
    "pet_p4_side_scene_json.c"
    "pet_p4_input.c"
    "pet_p4_input_core.c"
    "pet_p4_miniapp.c"
    "pet_p4_local_tools.c"
    "pet_p4_app_store.c"
    "pet_p4_storage_lane.c"
    "pet_p4_selection.c"
    "pet_p4_app_host.c"
    "pet_p4_resources.c"
    "pet_p4_resources_device.c"
    "pet_p4_native_work_window.c"
    "pet_p4_control_session.c"
    "pet_p4_widget_trace.c"
    "pet_p4_transport_audit.c"
    "pet_p4_sched_trace.c"
    "pet_p4_sched_trace_rpc.c"
    "pet_p4_spiffs_hint.c"
    "pet_p4_storage_io_trace.c"
    "pet_p4_storage_io_trace_rpc.c"
    "pet_p4_file_cleanup.c"
    "pet_p4_fs_activity.c"
    "pet_p4_program_core.c"
    "pet_p4_cells.c"
    "pet_p4_program_image.c"
    "pet_p4_program_runtime.c"
    "pet_p4_program_timers.c"
    "pet_p4_event_bus.c"
    "pet_p4_observation.c"
    "pet_p4_collection.c"
    "pet_p4_collection_host.c"
    "pet_p4_host_collection.c"
    "pet_p4_program_host.c"
    "pet_p4_program_group.c"
    "pet_p4_program_scheduler.c"
    "pet_p4_program_registry.c"
    "pet_p4_program_host_device.c"
    "pet_p4_program_store.c"
    "pet_p4_program_persistence.c"
    "pet_p4_program_activation.c"
    "pet_p4_component_program.c"
    "pet_p4_variable_owners.c"
    "pet_p4_component_program_session.c"
    "pet_p4_program_probe.c"
    "pet_p4_program_publication_probe.c"
    "pet_p4_program_session_probe.c"
    "pet_p4_program_main_probe.c"
    "pet_p4_trusted_services.c"
    "pet_p4_trusted_services_device.c"
    "pet_p4_surface.c"
    "pet_p4_canvas.c"
    "pet_p4_particles.c"
    "pet_p4_form_v2.c"
    "pet_p4_form_v3.c"
    "pet_p4_widget_data.c"
    "pet_p4_media.c"
    "pet_p4_media_codec.c"
    "pet_p4_builtin_components_data.c"
    "pet_p4_ota.c"
    "pet_p4_protocol.c"
    "pet_p4_board_probe.c"
    "pet_p4_raw_assets.c"
    "pet_p4_stats.c"
    "pet_p4_touch.c"
    ${panel_touch_source}
    "pet_p4_touch_core.c"
    "pet_p4_slice_core.c"
    "pet_p4_fruit_core.c"
    "pet_p4_usb_native.c"
    "pet_p4_usb_descriptors.c"
    "pet_p4_renderer.c"
    "pet_p4_view.c"
    "pet_p4_voice_feedback.c"
    ${ble_desktop_source}
  INCLUDE_DIRS
    "."
  PRIV_INCLUDE_DIRS
    "${IDF_PATH}/components/spiffs/spiffs/src"
  LDFRAGMENTS ${pet_h264_ldfragments}
  REQUIRES
    ${settings_requires}
    hachi_wamr
    pthread
    esp_adc
    esp_timer
    esp_driver_gpio
    esp_driver_jpeg
    esp_driver_ppa
    esp_driver_uart
    esp_driver_usb_serial_jtag
    espressif__esp_h264
    espressif__esp-sr
    esp_lcd
    esp_partition
    usb
    espressif__esp_lcd_touch
    espressif__esp_lcd_touch_gt911
    app_update
    json
    lvgl
    mbedtls
    nvs_flash
    spiffs
    tinyusb
)

target_compile_definitions(${COMPONENT_LIB} PRIVATE PET_P4_SHARED_VALIDATORS=1)
set_source_files_properties("pet_p4_validators.c" PROPERTIES COMPILE_OPTIONS "-O2")

if(ble_desktop_source STREQUAL "pet_p4_ble.c")
  target_compile_definitions(${COMPONENT_LIB} PRIVATE PET_P4_HAS_BLE=1)
  set_property(SOURCE "pet_p4_ble.c" APPEND PROPERTY COMPILE_OPTIONS "-Oz")
endif()

if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  set_property(SOURCE "pet_p4_community.c" "pet_p4_community_crypto.c" "pet_p4_community_profile.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore")
endif()
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" OR "$ENV{PET_P4_USB_NETWORK}" STREQUAL "1")
  set(community_generator "${CMAKE_CURRENT_LIST_DIR}/../tools/community_build_config.py")
  set(community_public "${CMAKE_BINARY_DIR}/config/petui_community_public.generated.h")
  execute_process(COMMAND "${PYTHON}" "${community_generator}" "${community_public}"
    RESULT_VARIABLE community_result)
  if(NOT community_result EQUAL 0)
    message(FATAL_ERROR "Invalid PETUI_COMMUNITY_CONFIG_INPUT")
  endif()
  add_custom_target(pet_community_public_config
    COMMAND "${PYTHON}" "${community_generator}" "${community_public}" VERBATIM)
  add_dependencies(${COMPONENT_LIB} pet_community_public_config)
endif()
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  idf_component_get_property(pet_h264_dir espressif__esp_h264 COMPONENT_DIR)
  target_include_directories(${COMPONENT_LIB} PRIVATE "${pet_h264_dir}/sw/libs/tinyh264_inc")
endif()

# Shared, OTA-updatable status cues live in the application, not appearance slots.
# Form declarations and OTA asset metadata are separate from the render and audio loops.
set_source_files_properties("pet_p4_form_v2.c" "pet_p4_form_v3.c" "pet_p4_assets.c"
  "pet_p4_wdt_deadlock.c" PROPERTIES COMPILE_OPTIONS "-Os")
# Retain compiler stack reports for the nested component/media render path.
# Large snapshots belong to renderer-owned storage, not the 10 KiB main stack.
set_source_files_properties("pet_p4_renderer.c" PROPERTIES COMPILE_OPTIONS "-fstack-usage;-Wframe-larger-than=4096")
# Bound declaration parsing/interpreter code growth as the PetUI contract grows.
# Keep audio DSP, video and per-pixel rendering at the configured performance
# optimization; the factory partition layout is validated separately.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  # Wi-Fi control/transport and metadata paths share the existing OTA slot.
  # Leave the renderer, PCM mixer and game/VM execution flags alone.
  set_source_files_properties("pet_p4_protocol.c" "pet_p4_media.c" "pet_p4_radio.c"
    "pet_p4_widget_data.c" "pet_p4_wifi_data.c" "pet_p4_wifi_data_cache.c" "pet_p4_wifi_data_sources.c"
    "pet_p4_device_wifi.c" "pet_p4_lan.c" "pet_p4_main.c"
    "pet_p4_raw_assets.c" "pet_p4_storage_io_trace_rpc.c" "pet_p4_component_ext.c"
    "pet_p4_local_tools.c" PROPERTIES COMPILE_OPTIONS "-Oz")
endif()
set_source_files_properties("pet_p4_sleep_schedule.c" "pet_p4_boot_target.c" PROPERTIES COMPILE_OPTIONS "-Oz")
set_source_files_properties("pet_p4_surface.c" "pet_p4_miniapp.c" PROPERTIES COMPILE_OPTIONS "-Os")
# New declaration/controller logic is not a pixel/DSP hot loop. Keep its OTA
# cost bounded without changing the VM, audio, renderer or partition budgets.
set_source_files_properties("pet_p4_component_program.c" "pet_p4_component_program_session.c" "pet_p4_variable_owners.c" PROPERTIES COMPILE_OPTIONS "-Os")
# Bounded lifecycle routing, never instructions, DSP or pixel processing.
set_source_files_properties("pet_p4_program_group.c" "pet_p4_program_scheduler.c" PROPERTIES COMPILE_OPTIONS "-Os")
# Cold install-time declaration validation and diagnostic serialization only.
set_source_files_properties("pet_p4_side_scene_json.c" PROPERTIES COMPILE_OPTIONS "-Os")
set_source_files_properties("pet_p4_diagnostics.c" "pet_p4_file_cleanup.c" PROPERTIES COMPILE_OPTIONS "-Oz")
# Component media storage and admission manage bounded buffers. The PCM
# decoder, speaker task and renderer are compiled separately.
set_source_files_properties("pet_p4_component_ext.c" "pet_p4_component_media.c"
  PROPERTIES COMPILE_OPTIONS "-Oz")
# Admission/queue/lifecycle/serialization controllers are separate from the
# unchanged integer instruction/runtime implementation and audio/render loops.
set_source_files_properties("pet_p4_program_host.c" "pet_p4_program_timers.c" "pet_p4_event_bus.c" "pet_p4_program_store.c" "pet_p4_app_store.c" PROPERTIES COMPILE_OPTIONS "-Os")
set_source_files_properties("pet_p4_program_persistence.c" "pet_p4_program_publication_probe.c" "pet_p4_ota.c" PROPERTIES COMPILE_OPTIONS "-Os")
# Opt-in fixed diagnostics are control/formatting code, not the interpreter or
# an audio/render hot loop. Keep measured production core optimization intact.
set_source_files_properties("pet_p4_program_probe.c" PROPERTIES COMPILE_OPTIONS "-Os")
set_source_files_properties("pet_p4_program_session_probe.c" PROPERTIES COMPILE_OPTIONS "-Os")
set_source_files_properties("pet_p4_program_main_probe.c" PROPERTIES COMPILE_OPTIONS "-Os")
set_source_files_properties("pet_p4_sched_trace_rpc.c" PROPERTIES COMPILE_OPTIONS "-Os")
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  # These paths run at setup, on admitted control requests, or at package load.
  set_property(SOURCE "pet_p4_system_settings.c" "pet_p4_wifi_clock.c"
    "pet_p4_form_v2.c" "pet_p4_form_v3.c" "pet_p4_side_scene_json.c"
    "pet_p4_ota.c" "pet_p4_app_host.c" "pet_p4_host_collection.c"
    "pet_p4_program_image.c" "pet_p4_program_persistence.c"
    "pet_p4_program_publication_probe.c" "pet_p4_program_session_probe.c"
    "pet_p4_program_main_probe.c" "pet_p4_resources.c"
    "pet_p4_app_store.c" "pet_p4_program_registry.c" "pet_p4_trusted_services.c"
    "pet_p4_input.c" "pet_p4_assets.c" "pet_p4_program_activation.c"
    "pet_p4_transport_audit.c" "pet_p4_collection_host.c" "pet_p4_component_events.c"
    "pet_p4_view.c" "pet_p4_conversation.c" "pet_p4_stats.c" "pet_p4_spiffs_hint.c" "pet_p4_board_probe.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz")
endif()
# Keep diagnostics and component network request handling compact on the pre-v3 OTA slot.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v1")
  set_property(SOURCE "pet_p4_diagnostics.c" "pet_p4_private_feed.c"
    "pet_component_network.c" "pet_component_network_device.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz")
endif()
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  # Share register save/restore sequences on cold configuration and provisioning paths.
  set_property(SOURCE "ble_budget_probe.c" "pet_p4_system_settings.c" "pet_p4_protocol.c"
    "pet_p4_lan.c" "pet_p4_component_ext.c" APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore")
endif()
# The reviewed v4 report consumes six actual module reports. Append this after
# the per-source optimization properties so their existing flags remain intact.
set_property(SOURCE "pet_p4_miniapp.c" "pet_p4_app_host.c" "pet_p4_form_v2.c"
  "pet_p4_surface.c" "pet_p4_host_collection.c"
  APPEND PROPERTY COMPILE_OPTIONS "-fstack-usage")

foreach(layer body mallet)
  target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/instruments/wooden_fish_${layer}.deflate" BINARY)
endforeach()
foreach(art center_background.jpg center_thumbs.deflate)
  target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/component-center/${art}" BINARY)
endforeach()
target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/fonts/pet_cn_16.deflate" BINARY)
target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/fonts/pet_cn_16_glyph_columns.deflate" BINARY)
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_font_glyph_columns.py" "--check"
  RESULT_VARIABLE PET_FONT_GLYPH_COLUMNS_STATUS
)
if(NOT PET_FONT_GLYPH_COLUMNS_STATUS EQUAL 0)
  message(FATAL_ERROR "Lossless column-packed font asset is stale")
endif()
target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/fonts/pet_cn_metrics.deflate" BINARY)
# Both inputs exist; only the gate-selected metrics symbols may survive GC.
# Parent must confirm this again in BOTH final linked images/maps.
target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/fonts/pet_cn_metrics_columns.deflate" BINARY)
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_font_native32.py" "--check"
  RESULT_VARIABLE PET_FONT_NATIVE32_STATUS
)
if(NOT PET_FONT_NATIVE32_STATUS EQUAL 0)
  message(FATAL_ERROR "Native32 source/identity asset is stale")
endif()
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_font_metrics_columns.py"
    "--source" "${CMAKE_CURRENT_LIST_DIR}/pet_p4_font_cn.c" "--check"
  RESULT_VARIABLE PET_FONT_COLUMNS_STATUS
)
if(NOT PET_FONT_COLUMNS_STATUS EQUAL 0)
  message(FATAL_ERROR "Native32 metric columns are stale")
endif()
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_font_metrics.py" "--check"
  RESULT_VARIABLE PET_FONT_METRICS_STATUS
)
if(NOT PET_FONT_METRICS_STATUS EQUAL 0)
  message(FATAL_ERROR "Stale lossless font metric asset")
endif()
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_font_asset.py" "--check"
  RESULT_VARIABLE PET_FONT_PACK_STATUS
)
if(NOT PET_FONT_PACK_STATUS EQUAL 0)
  message(FATAL_ERROR "Lossless font asset is stale; run tools/compress_font_asset.py")
endif()
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_instrument_assets.py" "--check"
  RESULT_VARIABLE PET_INSTRUMENT_PACK_STATUS
)
if(NOT PET_INSTRUMENT_PACK_STATUS EQUAL 0)
  message(FATAL_ERROR "Lossless instrument assets are stale; run tools/compress_instrument_assets.py")
endif()
file(SHA256 "${CMAKE_CURRENT_LIST_DIR}/../../pc/public/terrier-clips/error.wav" PET_ERROR_CUE_SHA)
file(SHA256 "${CMAKE_CURRENT_LIST_DIR}/../../pc/public/terrier-clips/waiting_user.wav" PET_WAIT_CUE_SHA)
if(NOT PET_ERROR_CUE_SHA STREQUAL PET_WAIT_CUE_SHA)
  message(FATAL_ERROR "Shared waiting/error cue changed: restore separate embedding before shipping")
endif()
# All seven factory cues keep exact PCM, stored once as lossless packed
# C data. Never also embed the original WAVs, which would erase the OTA saving.
execute_process(
  COMMAND "${PYTHON}" "${CMAKE_CURRENT_LIST_DIR}/../tools/compress_system_cues.py" "--check"
  RESULT_VARIABLE PET_CUE_PACKED_STATUS
)
if(NOT PET_CUE_PACKED_STATUS EQUAL 0)
  message(FATAL_ERROR "Stale lossless factory cue payload; run tools/compress_system_cues.py")
endif()

execute_process(
  COMMAND
    "${PYTHON}"
    "${CMAKE_CURRENT_LIST_DIR}/../tools/build_builtin_bundle.py"
    "--check"
  WORKING_DIRECTORY "${CMAKE_CURRENT_LIST_DIR}/.."
  RESULT_VARIABLE PET_P4_BUILTIN_BUNDLE_STATUS
)
if(NOT PET_P4_BUILTIN_BUNDLE_STATUS EQUAL 0)
  message(FATAL_ERROR "Embedded built-in component bundle is stale; run tools/build_builtin_bundle.py")
endif()

# Cover the index, bootstrap data and separately compressed WASM modules.
# A change to the generated file must invalidate even an incremental build.
set(pet_builtin_data "${CMAKE_CURRENT_LIST_DIR}/pet_p4_builtin_components_data.c")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${pet_builtin_data}")
file(SHA256 "${pet_builtin_data}" pet_builtin_digest)
set_property(SOURCE "pet_p4_miniapp.c" APPEND PROPERTY COMPILE_DEFINITIONS
  PET_P4_BUILTIN_DIGEST="${pet_builtin_digest}")

target_compile_definitions(
  ${COMPONENT_LIB}
  PRIVATE
    PET_P4_BUILD_GIT_SHA="${PET_P4_GIT_SHA}"
    PET_P4_BUILD_ID="${PET_P4_BUILD_ID}"
    PET_P4_BUILD_DIRTY=${PET_P4_BUILD_DIRTY}
    PET_P4_PROTOCOL_SCHEMA=${PET_P4_PROTOCOL_SCHEMA}
    PET_P4_UART_BAUD=${PET_P4_UART_BAUD}
)

idf_build_get_property(build_components BUILD_COMPONENTS)
if(tinyusb IN_LIST build_components)
  set(tinyusb_name tinyusb)
else()
  set(tinyusb_name espressif__tinyusb)
endif()

idf_component_get_property(tusb_lib ${tinyusb_name} COMPONENT_LIB)
target_include_directories(${tusb_lib} PUBLIC "${CMAKE_CURRENT_LIST_DIR}")
# pet_p4_usb_descriptors.c is compiled in the main component and provides the
# TinyUSB descriptor callbacks while this include path exposes tusb_config.h.

cmake_policy(SET CMP0079 NEW)
target_link_libraries(${tusb_lib} PRIVATE ${COMPONENT_LIB})

# ESP-SR emits a direct libc debug line during NS setup on some P4 builds.
# Keep that line off the shared UART without changing the DSP library.
target_link_options(${COMPONENT_LIB} INTERFACE "-Wl,--wrap=printf")

# Paste at the end of firmware/main/CMakeLists.txt (after component registration).
# Generated sources only; managed components, SDK packages and lockfiles are unchanged.
set(pet_volume_main "${CMAKE_CURRENT_SOURCE_DIR}")
idf_component_get_property(pet_volume_codec_lib espressif__esp_codec_dev COMPONENT_LIB)
idf_component_get_property(pet_volume_codec_dir espressif__esp_codec_dev COMPONENT_DIR)
set(pet_volume_generated "${CMAKE_BINARY_DIR}/pet_audio_master_volume_codec")
set(pet_volume_patcher "${pet_volume_main}/../tools/patch_audio_master_volume.py")
set(pet_volume_vendor_sources
  "esp_codec_dev.c" "device/es8311/es8311.c" "platform/audio_codec_ctrl_i2c.c")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${pet_volume_patcher}")
foreach(pet_volume_rel IN LISTS pet_volume_vendor_sources)
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
    "${pet_volume_codec_dir}/${pet_volume_rel}")
endforeach()
execute_process(
  COMMAND "${PYTHON}" "${pet_volume_patcher}"
    --vendor-dir "${pet_volume_codec_dir}" --output-dir "${pet_volume_generated}"
  RESULT_VARIABLE pet_volume_patch_status)
if(NOT pet_volume_patch_status EQUAL 0)
  message(FATAL_ERROR "Master-volume codec source hash/patch verification failed")
endif()
get_target_property(pet_volume_sources ${pet_volume_codec_lib} SOURCES)
set(pet_volume_replaced_sources)
set(pet_volume_replaced_count 0)
foreach(pet_volume_src IN LISTS pet_volume_sources)
  get_filename_component(pet_volume_abs "${pet_volume_src}" REALPATH BASE_DIR "${pet_volume_codec_dir}")
  set(pet_volume_new "${pet_volume_src}")
  foreach(pet_volume_rel IN LISTS pet_volume_vendor_sources)
    get_filename_component(pet_volume_original "${pet_volume_codec_dir}/${pet_volume_rel}" REALPATH)
    if(pet_volume_abs STREQUAL pet_volume_original)
      set(pet_volume_new "${pet_volume_generated}/${pet_volume_rel}")
      math(EXPR pet_volume_replaced_count "${pet_volume_replaced_count}+1")
    endif()
  endforeach()
  list(APPEND pet_volume_replaced_sources "${pet_volume_new}")
endforeach()
if(NOT pet_volume_replaced_count EQUAL 3)
  message(FATAL_ERROR "Master-volume codec target must replace exactly three pinned sources")
endif()
set_property(TARGET ${pet_volume_codec_lib} PROPERTY SOURCES "${pet_volume_replaced_sources}")
target_include_directories(${pet_volume_codec_lib} PRIVATE
  "${pet_volume_main}" "${pet_volume_codec_dir}" "${pet_volume_codec_dir}/device/es8311")
target_sources(${COMPONENT_LIB} PRIVATE
  "${pet_volume_main}/pet_p4_audio_volume.c"
  "${pet_volume_main}/pet_p4_audio_volume_deadline.c")
# Only these new cold modules use -Os; existing audio/DSP/vendor paths retain flags.
set_source_files_properties(
  "${pet_volume_main}/pet_p4_audio_volume.c"
  "${pet_volume_main}/pet_p4_audio_volume_deadline.c"
  PROPERTIES COMPILE_OPTIONS "-Os")


# Only the SDK collector sees this policy. Keep the SPIFFS layout, the
# cleanup implementation and the maximum number of GC attempts unchanged.
idf_component_get_property(pet_spiffs_lib spiffs COMPONENT_LIB)
idf_component_get_property(pet_spiffs_dir spiffs COMPONENT_DIR)
set(pet_gc_source "${pet_spiffs_dir}/spiffs/src/spiffs_gc.c")
set(pet_gc_config "${pet_spiffs_dir}/include/spiffs_config.h")
set(pet_gc_policy "${CMAKE_CURRENT_LIST_DIR}/pet_p4_spiffs_gc_policy.h")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
  "${pet_gc_source}" "${pet_gc_config}" "${pet_gc_policy}")
file(SHA256 "${pet_gc_source}" pet_gc_hash)
file(SHA256 "${pet_gc_config}" pet_gc_config_hash)
if(NOT pet_gc_hash STREQUAL "74eeeb674469a5e5e98fef11b86b39ddafba7d94125de6103b881cb87eca7516"
   OR NOT pet_gc_config_hash STREQUAL "7a0164f5c360fa0faf5488bc36f68c23494a6a535b11ea0dd48b437088f050df")
  message(FATAL_ERROR "Review unrecognized SPIFFS GC source or scoring configuration")
endif()
# A fully free block scores zero, which can beat one deleted and six live
# pages. Only consider blocks whose reclamation can recover actual space.
file(READ "${pet_gc_source}" pet_gc_text)
string(REPLACE "res == SPIFFS_OK /*&& deleted_pages_in_block > 0*/"
               "res == SPIFFS_OK && deleted_pages_in_block > 0"
               pet_gc_text "${pet_gc_text}")
string(SHA256 pet_gc_patched_hash "${pet_gc_text}")
if(NOT pet_gc_patched_hash STREQUAL "b37ef953c7c17a04ac68517730ada7b812b77bc8567e5768364b469495845f60")
  message(FATAL_ERROR "Unexpected SPIFFS GC eligibility change")
endif()
set(pet_gc_selected "${CMAKE_CURRENT_BINARY_DIR}/pet_p4_spiffs_gc.c")
file(CONFIGURE OUTPUT "${pet_gc_selected}"
  CONTENT "#include \"${pet_gc_policy}\"\n${pet_gc_text}" @ONLY)
get_target_property(pet_spiffs_sources ${pet_spiffs_lib} SOURCES)
set(pet_gc_replaced)
set(pet_gc_matches 0)
get_filename_component(pet_gc_original "${pet_gc_source}" REALPATH)
foreach(pet_spiffs_source IN LISTS pet_spiffs_sources)
  get_filename_component(pet_spiffs_abs "${pet_spiffs_source}" REALPATH BASE_DIR "${pet_spiffs_dir}")
  if(pet_spiffs_abs STREQUAL pet_gc_original)
    list(APPEND pet_gc_replaced "${pet_gc_selected}")
    math(EXPR pet_gc_matches "${pet_gc_matches}+1")
  else()
    list(APPEND pet_gc_replaced "${pet_spiffs_source}")
  endif()
endforeach()
if(NOT pet_gc_matches EQUAL 1)
  message(FATAL_ERROR "Expected exactly one reviewed SPIFFS GC source")
endif()
set_property(TARGET ${pet_spiffs_lib} PROPERTY SOURCES "${pet_gc_replaced}")
# Retain the SDK's file-specific logging warning setting.
set_property(SOURCE "${pet_gc_selected}" TARGET_DIRECTORY ${pet_spiffs_lib}
  PROPERTY COMPILE_FLAGS "-Wno-format")

# Pin the SDK restart implementation; V1 receives only the native V3 AHB reset
# pair in a build-local copy. The installed SDK and V3 source stay untouched.
set(pet_restart_patch "${CMAKE_CURRENT_LIST_DIR}/../tools/patch_p4_restart_ahb.py")
set(pet_restart_original "${IDF_PATH}/components/esp_system/port/soc/esp32p4/system_internal.c")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${pet_restart_patch}" "${pet_restart_original}")
execute_process(COMMAND "${PYTHON}" "${pet_restart_patch}" --sdk-dir "${IDF_PATH}" --build-dir "${CMAKE_BINARY_DIR}"
  RESULT_VARIABLE pet_restart_status OUTPUT_VARIABLE pet_restart_selected OUTPUT_STRIP_TRAILING_WHITESPACE)
if(NOT pet_restart_status EQUAL 0)
  message(FATAL_ERROR "Unrecognized P4 SDK restart source or invalid generated backport")
endif()
idf_component_get_property(pet_restart_lib esp_system COMPONENT_LIB)
idf_component_get_property(pet_restart_dir esp_system COMPONENT_DIR)
get_target_property(pet_restart_sources ${pet_restart_lib} SOURCES)
set(pet_restart_replaced)
set(pet_restart_count 0)
foreach(pet_restart_src IN LISTS pet_restart_sources)
  get_filename_component(pet_restart_abs "${pet_restart_src}" REALPATH BASE_DIR "${pet_restart_dir}")
  if(pet_restart_abs STREQUAL pet_restart_original)
    list(APPEND pet_restart_replaced "${pet_restart_selected}")
    math(EXPR pet_restart_count "${pet_restart_count}+1")
  else()
    list(APPEND pet_restart_replaced "${pet_restart_src}")
  endif()
endforeach()
if(NOT pet_restart_count EQUAL 1)
  message(FATAL_ERROR "P4 restart target must contain exactly one pinned source")
endif()
set_property(TARGET ${pet_restart_lib} PROPERTY SOURCES "${pet_restart_replaced}")


# Wi-Fi reports underruns. On v3, NV3049 also needs DMA buffer retirement
# rather than the bridge VSYNC. Legacy panels keep the SDK's default callback.
set(pet_lcd_dma_refresh OFF)
if("$ENV{PET_P4_LCD_PANEL_AUTO}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v3")
  set(pet_lcd_dma_refresh ON)
endif()
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" OR pet_lcd_dma_refresh)
  set(pet_lcd_patch_flags)
  if(NOT "$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
    list(APPEND pet_lcd_patch_flags --skip-underrun)
  endif()
  if(pet_lcd_dma_refresh)
    list(APPEND pet_lcd_patch_flags --dma-refresh)
  endif()
  idf_component_get_property(pet_lcd_driver esp_lcd COMPONENT_LIB)
  idf_component_get_property(pet_lcd_dir esp_lcd COMPONENT_DIR)
  set(pet_lcd_source "${pet_lcd_dir}/dsi/esp_lcd_panel_dpi.c")
  set(pet_lcd_generated "${CMAKE_CURRENT_BINARY_DIR}/pet_p4_pinned_panel_dpi.c")
  set(pet_lcd_patch "${CMAKE_CURRENT_LIST_DIR}/../tools/patch_p4_lcd_underrun.py")
  set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${pet_lcd_patch}" "${pet_lcd_source}")
  execute_process(COMMAND "${PYTHON}" "${pet_lcd_patch}" "${pet_lcd_source}" "${pet_lcd_generated}"
    ${pet_lcd_patch_flags} COMMAND_ERROR_IS_FATAL ANY)
  get_target_property(pet_lcd_sources ${pet_lcd_driver} SOURCES)
  set(pet_lcd_replaced)
  set(pet_lcd_count 0)
  foreach(pet_lcd_entry IN LISTS pet_lcd_sources)
    get_filename_component(pet_lcd_abs "${pet_lcd_entry}" REALPATH BASE_DIR "${pet_lcd_dir}")
    if(pet_lcd_abs STREQUAL pet_lcd_source)
      list(APPEND pet_lcd_replaced "${pet_lcd_generated}")
      math(EXPR pet_lcd_count "${pet_lcd_count}+1")
    else()
      list(APPEND pet_lcd_replaced "${pet_lcd_entry}")
    endif()
  endforeach()
  if(NOT pet_lcd_count EQUAL 1)
    message(FATAL_ERROR "ESP32-P4 LCD target must contain exactly one pinned DPI driver")
  endif()
  # The SDK file includes mipi_dsi_priv.h from its own directory.
  target_include_directories(${pet_lcd_driver} PRIVATE "${pet_lcd_dir}/dsi")
  set_property(TARGET ${pet_lcd_driver} PROPERTY SOURCES "${pet_lcd_replaced}")
endif()

# Keep time-sensitive media and drawing paths on the validated performance profile.
set_property(SOURCE "pet_p4_audio.c" "pet_p4_audio_frontend.c" "pet_p4_component_media.c"
  "pet_p4_audio_patch.c" "pet_p4_lcd.c" "pet_p4_font_bitmap.c"
  "pet_p4_wasm_trial.c" APPEND PROPERTY COMPILE_OPTIONS "-O2")
idf_component_get_property(wamr_lib hachi_wamr COMPONENT_LIB)
target_compile_options(${wamr_lib} PRIVATE "-O2")

if(CONFIG_BT_NIMBLE_ENABLED AND "$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
foreach(ble_size_component bt espressif__esp_hosted)
  idf_component_get_property(ble_size_lib ${ble_size_component} COMPONENT_LIB)
  target_compile_options(${ble_size_lib} PRIVATE "-Oz")
endforeach()
endif()

set_property(SOURCE "ble_budget_probe.c" "pet_p4_ble_accessory.c" "pet_p4_protocol.c" "pet_p4_component_ext.c"
  "pet_p4_side_scene.c" "pet_p4_wifi_data_sources.c" "pet_p4_renderer.c"
  APPEND PROPERTY COMPILE_OPTIONS "-Oz")

if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  # Package validation, metadata and lifecycle controllers share the BLE OTA budget.
  # Keep VM execution, media decoding, audio and per-pixel drawing flags intact.
  set_property(SOURCE "pet_p4_program_probe.c" "pet_p4_component_program.c"
    "pet_p4_component_program_session.c" "pet_p4_program_host.c"
    "pet_p4_program_store.c" "pet_p4_program_group.c"
    "pet_p4_resources_device.c" "pet_p4_storage_io_trace.c"
    "pet_p4_program_timers.c" "pet_p4_event_bus.c" "pet_p4_variable_owners.c"
    "pet_p4_surface.c" "pet_p4_private_feed.c" "pet_p4_mqtt_feed.c" "pet_p4_live_tls.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz")
endif()

if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v1")
  # V1 previously used O2 globally; preserve its application/DSP profile while
  # using the SDK size default. V3 already used the size default and retains
  # its existing per-file flags (including the explicit hot-path O2 above).
  # These compiler differences never gate Wi-Fi, HID or gesture features.
  set_property(SOURCE "pet_p4_system_settings.c" "pet_p4_reset_record.c"
    "pet_p4_boot_trace.c" "pet_p4_flash_phase.c" "pet_p4_native_panic.c"
    "pet_p4_app_host.c" "pet_p4_selection.c" "pet_p4_control_session.c"
    "pet_p4_widget_trace.c" "pet_p4_transport_audit.c" "pet_p4_sched_trace_rpc.c"
    "pet_p4_collection_host.c" "pet_p4_host_collection.c" "pet_p4_program_image.c"
    "pet_p4_program_registry.c" "pet_p4_program_activation.c"
    "pet_p4_trusted_services_device.c" "pet_p4_ota.c" "pet_p4_miniapp.c"
    "pet_p4_trusted_services.c" "pet_p4_collection.c"
    "pet_p4_conversation.c" "pet_p4_observation.c"
    "pet_p4_program_persistence.c" "pet_p4_program_session_probe.c"
    "pet_p4_input.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz")
  get_target_property(application_sources ${COMPONENT_LIB} SOURCES)
  foreach(application_source IN LISTS application_sources)
    get_source_file_property(application_options "${application_source}" COMPILE_OPTIONS)
    if(application_source MATCHES "\\.(c|cpp)$" AND NOT application_options MATCHES "-O[0-3sz]")
      set_property(SOURCE "${application_source}" APPEND PROPERTY COMPILE_OPTIONS "-O2")
    endif()
  endforeach()
  foreach(hot_component esp_audio_processor hachi_wamr tinyh264 espressif__esp_codec_dev
      espressif__esp_h264 espressif__esp_new_jpeg espressif__esp_audio_codec
      espressif__esp_audio_effects espressif__dl_fft espressif__esp-dsp)
    if(TARGET __idf_${hot_component})
      get_target_property(hot_type __idf_${hot_component} TYPE)
      if(NOT hot_type STREQUAL "INTERFACE_LIBRARY")
        target_compile_options(__idf_${hot_component} PRIVATE -O2)
      endif()
    endif()
  endforeach()
endif()

# Share RISC-V register-save sequences in cold setup/installation code.
# Keep interrupt handlers, USB, rendering, storage locking and audio untouched.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  set_property(SOURCE "pet_p4_program_probe.c" "pet_p4_program_session_probe.c"
    "pet_p4_program_main_probe.c" "pet_p4_form_v2.c" "pet_p4_form_v3.c"
    "pet_p4_component_ext.c" "pet_p4_component_program.c" "pet_p4_side_scene_json.c"
    "pet_p4_private_feed.c" "pet_p4_app_host.c" "pet_p4_app_store.c"
    "pet_p4_program_image.c" "pet_p4_program_persistence.c"
    "pet_p4_system_settings.c" "pet_p4_program_registry.c" "pet_p4_trusted_services.c"
    "pet_p4_protocol.c" "pet_p4_diagnostics.c" "pet_p4_surface.c"
    APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
endif()

# Measured v1 control-plane size profile; PCM/DSP/render/USB data paths retain flags.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v1")
  set_property(SOURCE "pet_p4_boot_dma.c" "pet_p4_fs_activity.c"
    "pet_p4_storage_lane.c" "pet_p4_system_cues.c" "pet_p4_reset_cost.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz")
  set_property(SOURCE "${pet_volume_generated}/device/es8311/es8311.c"
    "${pet_volume_generated}/platform/audio_codec_ctrl_i2c.c"
    "${pet_volume_codec_dir}/device/es7210/es7210.c"
    TARGET_DIRECTORY ${pet_volume_codec_lib} APPEND PROPERTY COMPILE_OPTIONS "-Oz")
  set_property(SOURCE "pet_p4_touch.c" "pet_p4_usb_native.c"
    APPEND PROPERTY COMPILE_DEFINITIONS PET_P4_COLD_INIT_SIZE=1)
endif()

# BLE-enabled v3 also shares the 3 MiB OTA partition. Use shared RISC-V
# register prologues for configuration and package storage, outside media / ISR paths.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v3" AND CONFIG_BT_NIMBLE_ENABLED)
  set_property(SOURCE "pet_p4_device_wifi.c" "pet_p4_wifi_clock.c" "pet_p4_wifi_data.c"
    "pet_p4_wifi_data_cache.c" "pet_p4_wifi_data_sources.c" "pet_p4_live_tls.c" "pet_p4_mqtt_feed.c"
    "pet_p4_resources_device.c" "pet_p4_program_store.c" "pet_p4_component_program_session.c"
    APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
endif()

# Keep the v1 OTA reserve by sharing prologues in network setup and feed workers.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v1")
  set_property(SOURCE "pet_p4_device_wifi.c" "pet_p4_wifi_clock.c" "pet_p4_wifi_data.c"
    "pet_p4_wifi_data_cache.c" "pet_p4_wifi_data_sources.c" "pet_p4_live_tls.c" "pet_p4_mqtt_feed.c"
    "pet_component_network.c" "pet_component_network_device.c"
    APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
endif()

# Share register-save code in Wi-Fi 6 install and pairing routines on both
# silicon revisions. Controller, interrupt and media code keep their flags.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1")
  set_property(SOURCE "pet_p4_miniapp.c" "pet_p4_resources_device.c"
    "pet_p4_ota.c" "pet_p4_program_store.c" "pet_p4_component_program_session.c"
    "pet_p4_collection_host.c" "pet_p4_host_collection.c" "pet_p4_trusted_services_device.c"
    "pet_p4_program_publication_probe.c" "pet_p4_program_group.c"
    "pet_p4_ble_accessory.c" "pet_p4_collection.c" "pet_p4_program_activation.c"
    APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
  # Apply the shared prologues to hosted control RPCs, outside the SDIO data path.
  idf_component_get_property(pet_hosted_lib espressif__esp_hosted COMPONENT_LIB)
  get_target_property(hosted_sources ${pet_hosted_lib} SOURCES)
  foreach(hosted_source IN LISTS hosted_sources)
    get_filename_component(hosted_name "${hosted_source}" NAME)
    if(hosted_name MATCHES "(^rpc_.*|.*[.]pb-c)[.]c$")
      set_property(SOURCE "${hosted_source}" TARGET_DIRECTORY ${pet_hosted_lib}
        APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
    endif()
  endforeach()
  if(CONFIG_BT_NIMBLE_ENABLED)
    idf_component_get_property(pet_bt_lib bt COMPONENT_LIB)
    idf_component_get_property(pet_bt_dir bt COMPONENT_DIR)
    set(nimble_host "${pet_bt_dir}/host/nimble/nimble/nimble/host/src")
    foreach(module ble_gap ble_gattc ble_gatts ble_gatts_lcl ble_att_svr ble_att_clt
        ble_sm ble_sm_sc ble_sm_lgcy ble_sm_cmd ble_hs_conn ble_hs_hci_cmd
        ble_hs_startup ble_hs_pvcy ble_store ble_store_util)
      set_property(SOURCE "${nimble_host}/${module}.c" TARGET_DIRECTORY ${pet_bt_lib}
        APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
    endforeach()
  endif()
endif()

if(NOT "$ENV{PET_P4_MIRUI_STACK_ARCHIVE}" STREQUAL "" AND
    (("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND CONFIG_BT_NIMBLE_ENABLED) OR
     ("$ENV{PET_P4_USB_NETWORK}" STREQUAL "1" AND "$ENV{PET_P4_CHIP_FAMILY}" STREQUAL "v3")))
  # Module decoding and validation happen on install or first open. Keep
  # instruction dispatch, guest execution and frame rendering at -O2.
  get_target_property(wamr_sources ${wamr_lib} SOURCES)
  foreach(wamr_source IN LISTS wamr_sources)
    get_filename_component(wamr_file "${wamr_source}" NAME)
    if(wamr_file MATCHES "^wasm_loader(_common)?[.]c$")
      set_property(SOURCE "${wamr_source}" TARGET_DIRECTORY ${wamr_lib}
        APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore")
    endif()
  endforeach()
endif()

# Full wireless images also include the desktop BLE service and 3D renderer.
# Compact the client protocol layers; radio, socket, TLS cipher and media loops
# retain their own performance settings.
if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" AND CONFIG_BT_NIMBLE_ENABLED
    AND NOT "$ENV{PET_P4_MIRUI_STACK_ARCHIVE}" STREQUAL "")
  # These bounded declarations and inventory routines run on installation or
  # handshake. Keep their shared parsers out of line on space-constrained builds.
  set_property(SOURCE "pet_component_network.c" "pet_component_network_device.c"
    "pet_component_usb_tunnel.c" "pet_p4_protocol.c" "pet_p4_surface.c"
    "pet_p4_program_probe.c" "pet_p4_trusted_services.c" "pet_p4_builtin_index.c"
    "pet_p4_radio.c" "pet_p4_media.c" "pet_p4_lan.c" "pet_p4_device_wifi.c"
    "pet_p4_wifi_data.c" "pet_p4_wifi_data_cache.c" "pet_p4_wifi_data_sources.c"
    "pet_p4_live_tls.c" "pet_p4_mqtt_feed.c" "pet_p4_ota.c" "pet_p4_ble.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore" "-fno-inline-functions-called-once")
  # Manifest/catalog parsing shares register prologues on the Wi-Fi release profiles.
  set_property(SOURCE "pet_p4_assets.c" APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
  # SDK certificate, provisioning and host RPC parsers are control-plane code.
  # Keep primitive ciphers, packet movement, BLE controller and media separately optimized.
  if(TARGET mbedx509)
    target_compile_options(mbedx509 PRIVATE -Oz -msave-restore)
  endif()
  set_property(SOURCE "pet_p4_program_store.c" "pet_p4_resources.c"
    "pet_p4_resources_device.c" "pet_p4_app_host.c" "pet_p4_program_host.c"
    "pet_p4_collection_host.c" "pet_p4_diagnostics.c" "pet_p4_miniapp.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore" "-fno-inline-small-functions")
  # Use shared prologues for status and configuration handlers. None run in
  # the interrupt, codec, rendering or socket packet hot paths.
  set_property(SOURCE "pet_p4_community_profile.c" "pet_p4_system_settings.c"
    "pet_p4_form_v2.c" "pet_p4_form_v3.c" "pet_p4_private_feed.c"
    "pet_p4_trusted_services_device.c" "pet_p4_diagnostics.c" "pet_p4_control_session.c"
    "pet_p4_component_program_session.c" "pet_p4_component_program.c"
    "pet_p4_local_tools.c" "pet_p4_program_activation.c" "pet_p4_program_group.c"
    "pet_p4_widget_data.c" "pet_p4_component_events.c" "pet_p4_side_scene.c"
    "pet_p4_stats.c" "pet_p4_conversation.c" "pet_p4_file_cleanup.c"
    "pet_p4_board_probe.c" "pet_p4_observation.c" "pet_p4_selection.c"
    "pet_p4_storage_io_trace_rpc.c" "pet_p4_sched_trace_rpc.c"
    "pet_p4_widget_trace.c" "pet_p4_transport_audit.c"
    "pet_component_vault.c" "pet_p4_community.c" "pet_p4_community_crypto.c"
    "pet_p4_side_scene_json.c" "pet_p4_app_store.c" "pet_p4_ble_accessory.c"
    "pet_p4_wifi_clock.c" "pet_p4_game.c" "pet_p4_behavior.c" "pet_p4_collection.c"
    "pet_p4_host_collection.c" "pet_p4_event_bus.c" "pet_p4_storage_lane.c"
    "pet_p4_native_work_window.c" "pet_p4_program_core.c" "pet_p4_program_image.c"
    "pet_p4_program_runtime.c" "pet_p4_program_timers.c" "pet_p4_program_scheduler.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore" "-fno-inline-functions-called-once")
  # R391: share register spills/restores on Wi-Fi 6 while keeping the
  # renderer's existing optimization level, per-function stack reports,
  # codec implementations and all input/output formats.
  set_property(SOURCE "pet_p4_renderer.c" APPEND PROPERTY COMPILE_OPTIONS "-msave-restore")
  # Keep the 128 KiB OTA reserve on the Wi-Fi release profile. Drop only
  # verbose SDK warnings in peripheral setup and network clients. Application,
  # radio recovery, USB, OTA and audio pipeline diagnostics retain their levels.
  # Never override a driver's opt-in debug logging or change the global level.
  if(CONFIG_LOG_MAXIMUM_LEVEL EQUAL 2 AND NOT CONFIG_I2C_ENABLE_DEBUG_LOG
      AND NOT CONFIG_I2S_ENABLE_DEBUG_LOG AND NOT CONFIG_LEDC_ENABLE_DEBUG_LOG)
    foreach(sdk_module esp_driver_i2c esp_driver_i2s esp_driver_ledc mqtt
        sdmmc tcp_transport esp-tls esp_http_client spi_flash)
      idf_component_get_property(sdk_target ${sdk_module} COMPONENT_LIB)
      get_target_property(sdk_type ${sdk_target} TYPE)
      if(sdk_type STREQUAL "STATIC_LIBRARY" OR sdk_type STREQUAL "OBJECT_LIBRARY")
        target_compile_definitions(${sdk_target} PRIVATE LOG_LOCAL_LEVEL=1)
      endif()
    endforeach()
  endif()
  get_target_property(ble_sources ${pet_bt_lib} SOURCES)
  foreach(ble_source IN LISTS ble_sources)
    if(ble_source MATCHES "/nimble/host/(services|store)/" OR
       ble_source MATCHES "/(ble_hs_(id|shutdown|stop|startup|pvcy)|ble_store[^/]*|ble_svc_[^/]*)[.]c$")
      set_property(SOURCE "${ble_source}" TARGET_DIRECTORY ${pet_bt_lib}
        APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore" "-fno-inline-small-functions")
    endif()
  endforeach()
  # Both cJSON archives must keep the SDK's -Os profile. Using -Oz and
  # save/restore stubs on only one makes JSON cost depend on link order.
  foreach(client_component mqtt esp_http_client esp-tls nvs_flash app_update protobuf-c
      esp_netif tcp_transport http_parser esp_http_server spiffs esp_partition esp_https_ota
      wifi_provisioning espressif__esp_wifi_remote console vfs esp_event)
    idf_component_get_property(client_lib ${client_component} COMPONENT_LIB)
    get_target_property(client_type ${client_lib} TYPE)
    if(client_type STREQUAL "STATIC_LIBRARY" OR client_type STREQUAL "OBJECT_LIBRARY")
      target_compile_options(${client_lib} PRIVATE -Oz -msave-restore)
    endif()
  endforeach()
endif()

if("$ENV{PET_P4_SYSTEM_WIFI}" STREQUAL "1" OR "$ENV{PET_P4_USB_NETWORK}" STREQUAL "1")
  set_property(SOURCE "pet_p4_font_bitmap.c" APPEND PROPERTY COMPILE_DEFINITIONS PET_FONT_PICO_PREDICTIVE=1)
  target_add_binary_data(${COMPONENT_LIB} "${CMAKE_CURRENT_LIST_DIR}/../assets/fonts/pet_cn_16_predictive.bin" BINARY)
endif()

if("$ENV{PET_P4_USB_NETWORK}" STREQUAL "1")
  # These tasks run on demand. Keep ISR, audio, media and rendering objects on
  # their original profiles, including the renderer's measured stack frames.
  set_property(SOURCE "pet_p4_protocol.c" "pet_p4_component_ext.c" "pet_p4_miniapp.c"
    "pet_p4_surface.c" "pet_p4_program_probe.c" "pet_p4_program_activation.c"
    "pet_p4_local_tools.c" "pet_p4_diagnostics.c" "pet_p4_component_program.c"
    "pet_component_network.c" "pet_component_network_device.c" "pet_component_usb_tunnel.c"
    "pet_p4_live_tls.c" "pet_p4_private_feed.c" "pet_p4_mqtt_feed.c" "pet_p4_wifi_data.c"
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore")
  foreach(usb_client mqtt esp_http_client esp-tls tcp_transport http_parser
      nvs_flash app_update esp_netif vfs)
    idf_component_get_property(usb_lib ${usb_client} COMPONENT_LIB)
    get_target_property(usb_type ${usb_lib} TYPE)
    if(usb_type STREQUAL "STATIC_LIBRARY")
      target_compile_options(${usb_lib} PRIVATE -Oz -msave-restore)
    endif()
  endforeach()
  # Keep hardware, stack-measured and latency-sensitive units separately compiled.
  # Let GCC remove redundant parsing and serialization across cold control paths.
  file(GLOB pico_control_files RELATIVE "${CMAKE_CURRENT_SOURCE_DIR}"
    "${CMAKE_CURRENT_SOURCE_DIR}/pet_p4_program_*.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/pet_p4_collection*.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/pet_p4_component_*.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/pet_p4_app_*.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/pet_p4_form_*.c")
  list(REMOVE_ITEM pico_control_files pet_p4_form_v2.c pet_p4_app_host.c)
  set_property(SOURCE ${pico_control_files} pet_component_network.c pet_p4_protocol.c
    pet_p4_trusted_services.c pet_p4_resources.c pet_p4_local_tools.c
    pet_p4_diagnostics.c pet_p4_control_session.c pet_p4_observation.c pet_p4_private_feed.c
    APPEND PROPERTY COMPILE_OPTIONS "-Oz" "-msave-restore" "-flto=4" "-ffat-lto-objects")
  # Keep decoder and audio DSP throughput under the Pico size profile.
  foreach(pico_hot espressif__esp_h264 tinyh264 espressif__esp_new_jpeg
      espressif__esp_audio_codec esp_audio_processor espressif__esp-dsp)
    if(TARGET __idf_${pico_hot})
      get_target_property(pico_hot_type __idf_${pico_hot} TYPE)
      if(pico_hot_type STREQUAL "STATIC_LIBRARY")
        target_compile_options(__idf_${pico_hot} PRIVATE -O2)
      endif()
    endif()
  endforeach()
  set_property(SOURCE "pet_p4_canvas.c" "pet_p4_assets.c"
    APPEND PROPERTY COMPILE_OPTIONS "-O2")
endif()
