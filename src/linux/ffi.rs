//! Narrow GTK 3.24 ABI. We use only opaque objects and documented public
//! functions, never GTK struct layouts. All widget operations run on the GUI
//! thread; callbacks queue actions rather than re-entering the player.
// The Mac build leaves out D-Bus (MPRIS, screen inhibit) and EGL/GLX.
#![cfg_attr(target_os = "macos", allow(dead_code))]
use std::ffi::{c_char, c_void};
pub type Ptr = *mut c_void;
pub type Str = *const c_char;
/// GdkRectangle.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
/// GdkKeymapKey.
#[repr(C)]
pub struct KeymapKey {
    pub keycode: u32,
    pub group: i32,
    pub level: i32,
}
#[repr(C)]
pub struct List {
    pub data: Ptr,
    pub next: *mut List,
}
/// GDBusInterfaceVTable.
#[repr(C)]
pub struct VTable {
    pub method_call: unsafe extern "C" fn(Ptr, Str, Str, Str, Str, Ptr, Ptr, Ptr),
    pub get_property: unsafe extern "C" fn(Ptr, Str, Str, Str, Str, *mut *mut Error, Ptr) -> Ptr,
    pub set_property:
        unsafe extern "C" fn(Ptr, Str, Str, Str, Str, Ptr, *mut *mut Error, Ptr) -> i32,
    pub padding: [Ptr; 8],
}
#[repr(C)]
pub struct Error {
    pub domain: u32,
    pub code: i32,
    pub message: Str,
}
#[link(name = "gtk-3")]
unsafe extern "C" {
    pub fn gtk_disable_setlocale();
    pub fn gtk_clipboard_get(selection: Ptr) -> Ptr;
    pub fn gtk_clipboard_set_image(clipboard: Ptr, pixbuf: Ptr);
    pub fn gtk_clipboard_store(clipboard: Ptr);
    pub fn gtk_clipboard_wait_for_uris(clipboard: Ptr) -> *mut *mut std::ffi::c_char;
    pub fn gtk_clipboard_wait_for_text(clipboard: Ptr) -> *mut std::ffi::c_char;
    pub fn gtk_entry_get_type() -> usize;
    pub fn gtk_editable_paste_clipboard(e: Ptr);
    pub fn gtk_editable_copy_clipboard(e: Ptr);
    pub fn gtk_editable_cut_clipboard(e: Ptr);
    pub fn gtk_editable_select_region(e: Ptr, from: i32, to: i32);
    pub fn gtk_window_iconify(w: Ptr);
    pub fn gtk_widget_set_name(w: Ptr, text: Str);
    pub fn gtk_widget_set_tooltip_text(w: Ptr, text: Str);
    pub fn gtk_widget_set_has_tooltip(w: Ptr, has: i32);
    pub fn gtk_widget_grab_focus(w: Ptr);
    pub fn gtk_init_check(argc: *mut i32, argv: *mut *mut *mut c_char) -> i32;
    pub fn gtk_builder_new() -> Ptr;
    pub fn gtk_builder_add_from_string(
        b: Ptr,
        data: Str,
        size: isize,
        error: *mut *mut Error,
    ) -> u32;
    pub fn gtk_builder_get_object(b: Ptr, name: Str) -> Ptr;
    pub fn gtk_builder_get_objects(b: Ptr) -> *mut List;
    pub fn gtk_widget_get_accessible(w: Ptr) -> Ptr;
    pub fn gtk_scrolled_window_get_vadjustment(w: Ptr) -> Ptr;
    pub fn gtk_container_set_focus_vadjustment(w: Ptr, adjustment: Ptr);
    pub fn gtk_widget_get_tooltip_text(w: Ptr) -> *mut c_char;
    pub fn gtk_widget_trigger_tooltip_query(w: Ptr);
    pub fn gtk_button_get_label(b: Ptr) -> Str;
    pub fn gtk_button_get_type() -> usize;
    pub fn gtk_get_event_widget(e: Ptr) -> Ptr;
    pub fn gtk_button_new() -> Ptr;
    pub fn gtk_container_get_children(c: Ptr) -> *mut GList;
    pub fn gtk_stack_set_visible_child_name(s: Ptr, name: Str);
    pub fn gtk_adjustment_set_value(a: Ptr, value: f64);
    pub fn gtk_label_new(text: Str) -> Ptr;
    pub fn gtk_label_set_xalign(l: Ptr, x: f32);
    pub fn gtk_label_set_ellipsize(l: Ptr, mode: i32);
    pub fn gtk_label_set_width_chars(l: Ptr, n: i32);
    pub fn gtk_image_new() -> Ptr;
    pub fn gtk_box_new(orientation: i32, spacing: i32) -> Ptr;
    pub fn gtk_box_pack_start(b: Ptr, child: Ptr, expand: i32, fill: i32, padding: u32);
    pub fn gtk_bin_get_child(b: Ptr) -> Ptr;
    pub fn gtk_container_add(b: Ptr, child: Ptr);
    pub fn gtk_container_remove(b: Ptr, child: Ptr);
    pub fn gtk_widget_show_all(w: Ptr);
    pub fn gtk_widget_get_parent(w: Ptr) -> Ptr;
    pub fn gtk_widget_set_size_request(w: Ptr, width: i32, height: i32);
    pub fn gtk_list_box_insert(l: Ptr, child: Ptr, at: i32);
    pub fn gtk_list_box_get_row_at_index(l: Ptr, i: i32) -> Ptr;
    pub fn gtk_list_box_set_selection_mode(l: Ptr, mode: i32);
    pub fn gtk_list_box_row_get_index(row: Ptr) -> i32;
    pub fn gtk_list_box_row_set_activatable(row: Ptr, on: i32);
    pub fn gtk_clipboard_set_text(c: Ptr, text: Str, len: i32);
    pub fn gtk_range_get_type() -> usize;
    pub fn gtk_combo_box_get_type() -> usize;
    pub fn gtk_css_provider_new() -> Ptr;
    pub fn gtk_css_provider_load_from_data(
        p: Ptr,
        data: Str,
        size: isize,
        error: *mut *mut Error,
    ) -> i32;
    pub fn gtk_style_context_add_provider_for_screen(screen: Ptr, p: Ptr, priority: u32);
    pub fn gtk_settings_get_default() -> Ptr;
    pub fn gtk_window_set_title(w: Ptr, text: Str);
    pub fn gtk_window_set_icon_name(w: Ptr, name: Str);
    pub fn gtk_window_set_keep_above(w: Ptr, setting: i32);
    pub fn gtk_toggle_button_get_active(w: Ptr) -> i32;
    pub fn gtk_toggle_button_set_active(w: Ptr, active: i32);
    pub fn gtk_window_set_focus(w: Ptr, focus: Ptr);
    pub fn gtk_window_get_focus(w: Ptr) -> Ptr;
    pub fn gtk_window_get_focus_visible(w: Ptr) -> i32;
    pub fn gtk_window_fullscreen(w: Ptr);
    pub fn gtk_window_unfullscreen(w: Ptr);
    pub fn gtk_show_uri_on_window(
        parent: Ptr,
        uri: Str,
        timestamp: u32,
        error: *mut *mut Error,
    ) -> i32;
    pub fn gtk_window_resize(w: Ptr, width: i32, height: i32);
    pub fn gtk_window_get_size(w: Ptr, width: *mut i32, height: *mut i32);
    pub fn gtk_window_is_maximized(w: Ptr) -> i32;
    pub fn gtk_widget_get_style_context(w: Ptr) -> Ptr;
    pub fn gtk_style_context_add_class(c: Ptr, name: Str);
    pub fn gtk_style_context_remove_class(c: Ptr, name: Str);
    pub fn gtk_widget_show(w: Ptr);
    pub fn gtk_widget_hide(w: Ptr);
    pub fn gtk_widget_get_visible(w: Ptr) -> i32;
    pub fn gtk_widget_hide_on_delete(w: Ptr) -> i32;
    pub fn gtk_widget_set_visible(w: Ptr, value: i32);
    pub fn gtk_window_present(w: Ptr);
    pub fn gtk_widget_set_sensitive(w: Ptr, value: i32);
    pub fn gtk_widget_destroy(w: Ptr);
    pub fn gtk_widget_get_allocated_width(w: Ptr) -> i32;
    pub fn gtk_widget_get_allocated_height(w: Ptr) -> i32;
    pub fn gtk_scrolled_window_set_max_content_height(w: Ptr, height: i32);
    pub fn gtk_widget_get_scale_factor(w: Ptr) -> i32;
    pub fn gtk_widget_get_mapped(w: Ptr) -> i32;
    pub fn gtk_widget_add_events(w: Ptr, mask: i32);
    pub fn gtk_widget_queue_draw(w: Ptr);
    pub fn gtk_widget_realize(w: Ptr);
    pub fn gtk_gl_area_make_current(area: Ptr);
    pub fn gtk_gl_area_get_error(area: Ptr) -> *mut Error;
    pub fn gtk_gl_area_set_use_es(area: Ptr, state: i32);
    pub fn gtk_gl_area_set_required_version(area: Ptr, major: i32, minor: i32);
    pub fn gtk_gl_area_set_auto_render(area: Ptr, state: i32);
    pub fn gtk_gl_area_queue_render(area: Ptr);
    pub fn gtk_label_set_text(l: Ptr, text: Str);
    pub fn gtk_button_set_label(b: Ptr, text: Str);
    pub fn gtk_label_get_text(l: Ptr) -> Str;
    pub fn gtk_entry_get_text(e: Ptr) -> Str;
    pub fn gtk_entry_set_text(e: Ptr, text: Str);
    pub fn gtk_range_set_value(w: Ptr, value: f64);
    pub fn gtk_range_set_range(w: Ptr, low: f64, high: f64);
    pub fn gtk_range_set_increments(w: Ptr, step: f64, page: f64);
    pub fn gtk_scale_add_mark(w: Ptr, value: f64, pos: i32, markup: Str);
    pub fn gtk_scale_clear_marks(w: Ptr);
    pub fn gtk_combo_box_text_remove_all(w: Ptr);
    pub fn gtk_combo_box_text_append_text(w: Ptr, text: Str);
    pub fn gtk_combo_box_set_active(w: Ptr, index: i32);
    pub fn gtk_combo_box_get_active(w: Ptr) -> i32;
    pub fn gtk_cell_layout_get_cells(w: Ptr) -> *mut GList;
    pub fn gtk_popover_set_relative_to(w: Ptr, relative: Ptr);
    pub fn gtk_popover_popup(w: Ptr);
    pub fn gtk_popover_popdown(w: Ptr);
    pub fn gtk_popover_set_pointing_to(w: Ptr, rect: *const Rect);
    pub fn gtk_popover_set_modal(w: Ptr, modal: i32);
    pub fn gtk_image_set_from_surface(img: Ptr, surface: Ptr);
    pub fn gtk_range_get_range_rect(range: Ptr, rect: *mut Rect);
    pub fn gdk_event_get_coords(e: Ptr, x: *mut f64, y: *mut f64) -> i32;
    pub fn gdk_event_get_root_coords(e: Ptr, x: *mut f64, y: *mut f64) -> i32;
    pub fn gtk_widget_get_window(w: Ptr) -> Ptr;
    pub fn gtk_widget_get_toplevel(w: Ptr) -> Ptr;
    pub fn gdk_cursor_new_from_name(display: Ptr, name: Str) -> Ptr;
    pub fn gdk_window_set_cursor(w: Ptr, cursor: Ptr);
    pub fn gdk_window_get_origin(w: Ptr, x: *mut i32, y: *mut i32) -> i32;
    pub fn gtk_widget_translate_coordinates(
        src: Ptr,
        dest: Ptr,
        x: i32,
        y: i32,
        dx: *mut i32,
        dy: *mut i32,
    ) -> i32;
    pub fn gtk_file_chooser_native_new(
        title: Str,
        parent: Ptr,
        action: i32,
        accept: Str,
        cancel: Str,
    ) -> Ptr;
    pub fn gtk_file_chooser_set_select_multiple(w: Ptr, multiple: i32);
    pub fn gtk_file_chooser_get_filenames(w: Ptr) -> *mut List;
    pub fn gtk_file_chooser_set_do_overwrite_confirmation(w: Ptr, value: i32);
    pub fn gtk_file_chooser_set_current_name(w: Ptr, text: Str);
    pub fn gtk_file_chooser_set_current_folder(w: Ptr, path: Str) -> i32;
    pub fn gtk_popover_get_relative_to(w: Ptr) -> Ptr;
    pub fn gtk_widget_set_halign(w: Ptr, align: i32);
    pub fn gtk_widget_set_margin_top(w: Ptr, margin: i32);
    pub fn gtk_native_dialog_show(w: Ptr);
    pub fn gtk_native_dialog_destroy(w: Ptr);
    pub fn gtk_native_dialog_set_modal(w: Ptr, modal: i32);
    pub fn gtk_drag_dest_set(w: Ptr, flags: i32, targets: Ptr, n: i32, actions: i32);
    pub fn gtk_drag_dest_add_uri_targets(w: Ptr);
    pub fn gtk_selection_data_get_uris(w: Ptr) -> *mut *mut c_char;
    pub fn gtk_main_iteration_do(block: i32) -> i32;
    pub fn gtk_events_pending() -> i32;
}
#[repr(C)]
pub struct GList {
    pub data: Ptr,
    pub next: *mut GList,
    pub prev: *mut GList,
}
#[link(name = "gdk-3")]
unsafe extern "C" {
    pub fn gdk_screen_get_default() -> Ptr;
    pub fn gdk_atom_intern(name: Str, only_if_exists: i32) -> Ptr;
    pub fn gdk_pixbuf_get_from_surface(s: Ptr, x: i32, y: i32, w: i32, h: i32) -> Ptr;
    pub fn gdk_display_get_default() -> Ptr;
    pub fn gdk_window_get_state(w: Ptr) -> i32;
    pub fn gdk_event_get_keycode(event: Ptr, code: *mut u16) -> i32;
    pub fn gdk_keymap_get_for_display(display: Ptr) -> Ptr;
    pub fn gdk_keymap_get_entries_for_keycode(
        map: Ptr,
        code: u32,
        keys: *mut *mut KeymapKey,
        vals: *mut *mut u32,
        n: *mut i32,
    ) -> i32;
    #[cfg(target_os = "linux")]
    pub fn gdk_x11_display_get_type() -> usize;
    #[cfg(target_os = "linux")]
    pub fn gdk_x11_display_get_xdisplay(d: Ptr) -> Ptr;
    #[cfg(target_os = "linux")]
    pub fn gdk_wayland_display_get_type() -> usize;
    #[cfg(target_os = "linux")]
    pub fn gdk_wayland_display_get_wl_display(d: Ptr) -> Ptr;
    pub fn gdk_event_get_keyval(event: Ptr, val: *mut u32) -> i32;
    pub fn gdk_event_get_state(event: Ptr, state: *mut u32) -> i32;
    pub fn gdk_event_get_button(event: Ptr, button: *mut u32) -> i32;
    pub fn gdk_event_get_event_type(event: Ptr) -> i32;
    pub fn gdk_event_get_scroll_direction(event: Ptr, dir: *mut i32) -> i32;
    pub fn gdk_event_get_scroll_deltas(event: Ptr, x: *mut f64, y: *mut f64) -> i32;
}
#[link(name = "gobject-2.0")]
unsafe extern "C" {
    pub fn g_signal_connect_data(
        w: Ptr,
        signal: Str,
        handler: *const (),
        data: Ptr,
        cleanup: Ptr,
        flags: i32,
    ) -> usize;
    pub fn g_signal_handler_disconnect(w: Ptr, handler: usize);
    pub fn g_object_unref(o: Ptr);
    pub fn g_object_set(o: Ptr, property: Str, ...);
    pub fn g_type_check_instance_is_a(o: Ptr, typ: usize) -> i32;
}
#[link(name = "atk-1.0")]
unsafe extern "C" {
    pub fn atk_object_set_name(o: Ptr, name: Str);
    pub fn atk_object_get_name(o: Ptr) -> Str;
    pub fn atk_object_set_role(o: Ptr, role: i32);
    pub fn atk_object_notify_state_change(o: Ptr, state: u64, value: i32);
}
#[link(name = "gio-2.0")]
unsafe extern "C" {
    pub fn g_file_new_for_uri(uri: *const c_char) -> Ptr;
    pub fn g_file_get_path(file: Ptr) -> *mut c_char;
    pub fn g_bus_get_sync(bus: i32, cancellable: Ptr, error: *mut *mut Error) -> Ptr;
    pub fn g_bus_own_name(
        bus: i32,
        name: Str,
        flags: i32,
        bus_acquired: Option<unsafe extern "C" fn(Ptr, Str, Ptr)>,
        name_acquired: Option<unsafe extern "C" fn(Ptr, Str, Ptr)>,
        name_lost: Option<unsafe extern "C" fn(Ptr, Str, Ptr)>,
        data: Ptr,
        free: Ptr,
    ) -> u32;
    pub fn g_dbus_node_info_new_for_xml(xml: Str, error: *mut *mut Error) -> Ptr;
    pub fn g_dbus_node_info_lookup_interface(node: Ptr, name: Str) -> Ptr;
    pub fn g_dbus_connection_register_object(
        connection: Ptr,
        path: Str,
        interface: Ptr,
        vtable: *const VTable,
        data: Ptr,
        free: Ptr,
        error: *mut *mut Error,
    ) -> u32;
    pub fn g_dbus_connection_emit_signal(
        connection: Ptr,
        destination: Str,
        path: Str,
        interface: Str,
        signal: Str,
        parameters: Ptr,
        error: *mut *mut Error,
    ) -> i32;
    pub fn g_dbus_method_invocation_return_value(invocation: Ptr, value: Ptr);
    pub fn g_dbus_method_invocation_return_dbus_error(invocation: Ptr, name: Str, message: Str);
    pub fn g_dbus_connection_call_sync(
        connection: Ptr,
        name: Str,
        path: Str,
        interface: Str,
        method: Str,
        parameters: Ptr,
        reply_type: Ptr,
        flags: i32,
        timeout_ms: i32,
        cancellable: Ptr,
        error: *mut *mut Error,
    ) -> Ptr;
}
#[link(name = "glib-2.0")]
unsafe extern "C" {
    pub fn g_error_free(e: *mut Error);
    pub fn g_free(p: Ptr);
    pub fn g_date_time_new_now_local() -> Ptr;
    pub fn g_date_time_add_seconds(t: Ptr, seconds: f64) -> Ptr;
    pub fn g_date_time_format(t: Ptr, format: Str) -> *mut c_char;
    pub fn g_date_time_unref(t: Ptr);
    pub fn g_filename_to_uri(name: Str, host: Str, error: *mut *mut Error) -> *mut c_char;
    pub fn g_slist_free(l: *mut List);
    pub fn g_list_free(l: *mut GList);
    pub fn g_strfreev(p: *mut *mut c_char);
    pub fn g_set_application_name(name: Str);
    pub fn g_set_prgname(name: Str);
    pub fn g_main_context_wakeup(context: Ptr);
    pub fn g_timeout_add(ms: u32, callback: unsafe extern "C" fn(Ptr) -> i32, data: Ptr) -> u32;
    pub fn g_source_remove(tag: u32) -> i32;
    pub fn g_unix_signal_add(
        signal: i32,
        callback: unsafe extern "C" fn(Ptr) -> i32,
        data: Ptr,
    ) -> u32;
    pub fn g_variant_new(format: Str, ...) -> Ptr;
    pub fn g_variant_get(value: Ptr, format: Str, ...);
    pub fn g_variant_unref(value: Ptr);
    pub fn g_variant_new_parsed(format: Str, ...) -> Ptr;
    pub fn g_variant_new_string(s: Str) -> Ptr;
    pub fn g_variant_new_double(v: f64) -> Ptr;
    pub fn g_variant_new_boolean(v: i32) -> Ptr;
    pub fn g_variant_new_int64(v: i64) -> Ptr;
    pub fn g_variant_get_string(v: Ptr, length: *mut usize) -> Str;
    pub fn g_variant_get_double(v: Ptr) -> f64;
}
#[link(name = "cairo")]
unsafe extern "C" {
    pub fn cairo_image_surface_create(format: i32, w: i32, h: i32) -> Ptr;
    pub fn cairo_surface_status(s: Ptr) -> i32;
    pub fn cairo_surface_flush(s: Ptr);
    pub fn cairo_surface_finish(s: Ptr);
    pub fn cairo_image_surface_create_for_data(
        data: Ptr,
        format: i32,
        w: i32,
        h: i32,
        stride: i32,
    ) -> Ptr;
    pub fn cairo_image_surface_get_stride(s: Ptr) -> i32;
    pub fn cairo_image_surface_get_data(s: Ptr) -> Ptr;
    pub fn cairo_surface_mark_dirty(s: Ptr);
    pub fn cairo_surface_set_device_scale(s: Ptr, sx: f64, sy: f64);
    pub fn cairo_set_source_surface(cr: Ptr, s: Ptr, x: f64, y: f64);
    pub fn cairo_paint(cr: Ptr);
    pub fn cairo_save(cr: Ptr);
    pub fn cairo_restore(cr: Ptr);
    pub fn cairo_move_to(cr: Ptr, x: f64, y: f64);
    pub fn cairo_set_font_size(cr: Ptr, size: f64);
    pub fn cairo_select_font_face(cr: Ptr, family: Str, slant: i32, weight: i32);
    pub fn cairo_show_text(cr: Ptr, text: Str);
    pub fn cairo_translate(cr: Ptr, x: f64, y: f64);
    pub fn cairo_rectangle(cr: Ptr, x: f64, y: f64, w: f64, h: f64);
    pub fn cairo_clip(cr: Ptr);
    pub fn cairo_reset_clip(cr: Ptr);
    pub fn cairo_set_source_rgba(cr: Ptr, r: f64, g: f64, b: f64, a: f64);
    pub fn cairo_fill(cr: Ptr);
    pub fn cairo_scale(cr: Ptr, x: f64, y: f64);
    pub fn cairo_surface_destroy(s: Ptr);
}
#[cfg(target_os = "linux")]
#[link(name = "GL")]
unsafe extern "C" {
    pub fn glXGetProcAddressARB(name: Str) -> Ptr;
    pub fn glGetIntegerv(param: u32, value: *mut i32);
    pub fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, data: Ptr);
    pub fn glBindFramebuffer(target: u32, framebuffer: u32);
}
#[cfg(target_os = "linux")]
#[link(name = "EGL")]
unsafe extern "C" {
    pub fn eglGetProcAddress(name: Str) -> Ptr;
    pub fn eglGetCurrentContext() -> Ptr;
}
