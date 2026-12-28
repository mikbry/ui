#define _GNU_SOURCE
#define MIKUI_ATSPI_TESTING 1 // per-bridge seams; never defined in production
#include <dirent.h>
#include <sys/resource.h>
// Standalone so the descriptor count belongs to this test process. Exercise
// the production callbacks without exporting a test ABI or needing a display.
#include <errno.h>
#include <fcntl.h>
#include "bridge.c"
#include <sys/socket.h>
#include <unistd.h>

// One plain object: a name, a role index and the states of the first bridge.
static void add_node(Bus *bus, uint64_t id, uint64_t parent, const char *name,
                     const char *description, uint32_t role, const int32_t *bounds,
                     int disabled, int focusable, int press, int focused, int live, int active) {
    MikuiAtspiNode node = { .id = id, .parent = parent, .name = name,
        .description = description, .role = role,
        .states = (disabled ? IS_DISABLED : 0) | (focusable ? IS_FOCUSABLE : 0) |
                  (press ? HAS_PRESS : 0) | (focused ? IS_FOCUSED : 0) |
                  (live ? IS_LIVE : 0) | (active ? IS_ACTIVE : 0) };
    memcpy(node.bounds, bounds, sizeof node.bounds);
    mikui_atspi_add(bus, &node);
}

static int descriptors(void) {
    g_autoptr(GDir) dir = g_dir_open("/proc/self/fd", 0, NULL);
    g_assert_nonnull(dir);
    int count = 0;
    while (g_dir_read_name(dir)) count++;
    return count;
}

static int closed, finalized;

static void on_closed(GDBusConnection *connection, gboolean vanished, GError *error, gpointer data) {
    Bus *bus = data;
    g_assert_true(bus->closing || vanished);
    g_assert_false(bus->accept);
    g_assert_cmpint(bus->request, ==, 0);
    g_assert_nonnull(g_hash_table_lookup(bus->frame, ROOT));
    closed++;
}

static void on_finalize(gpointer data, GObject *object) {
    g_atomic_int_inc(&finalized);
}

static void close_pair(gboolean peer_first) {
    int pair[2];
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_STREAM, 0, pair), ==, 0);
    GSocket *socket = g_socket_new_from_fd(pair[0], NULL);
    GSocketConnection *stream = g_socket_connection_factory_create_connection(socket);
    g_object_unref(socket);
    Bus *bus = g_new0(Bus, 1);
    bus->context = g_main_context_new();
    g_main_context_push_thread_default(bus->context);
    own_connection(bus, g_dbus_connection_new_sync(G_IO_STREAM(stream), NULL,
        G_DBUS_CONNECTION_FLAGS_NONE, NULL, NULL, NULL));
    g_main_context_pop_thread_default(bus->context);
    g_object_unref(stream);
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus)); // as attach does, before exposing
    g_object_weak_ref(G_OBJECT(bus->connection), on_finalize, NULL);
    g_signal_connect(bus->connection, "closed", G_CALLBACK(on_closed), bus);
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus);
    if (peer_first) {
        close(pair[1]);
        for (int i = 0; i < 1000 && !bus->closed; i++) {
            mikui_atspi_poll(bus, TRUE);
            g_usleep(1000);
        }
        g_assert_true(bus->closed);
    } else {
        bus->accept = TRUE;
        bus->request = 2;
    }
    mikui_atspi_close(bus);
    if (!peer_first) close(pair[1]);
}

static void repeated_close(void) {
    close_pair(FALSE); // Warm up GIO's shared worker and wakeup descriptors.
    int before = descriptors();
    for (int i = 0; i < 20; i++) close_pair(FALSE);
    close_pair(TRUE); // Peer disconnect was already dispatched by poll.
    // Allow worker refs to retire, without iterating any context for the bridge.
    for (int i = 0; i < 1000 && (g_atomic_int_get(&finalized) != 22 ||
                                 descriptors() > before); i++)
        g_usleep(1000);
    g_assert_cmpint(closed, ==, 22);
    g_assert_cmpint(g_atomic_int_get(&finalized), ==, 22);
    g_assert_cmpint(descriptors(), <=, before);
}

typedef struct {
    Bus *bus;
    int calls, accepted;
} Burst;

static gboolean try_action(gpointer data) {
    Burst *burst = data;
    Node node = { .id = ++burst->calls };
    g_autoptr(GVariant) result = g_variant_ref_sink(request(burst->bus, &node, 2, TRUE));
    gboolean accepted;
    g_variant_get(result, "(b)", &accepted);
    burst->accepted += accepted;
    return G_SOURCE_REMOVE;
}

static gboolean repeat(gpointer data) {
    int *iterations = data;
    (*iterations)++;
    return G_SOURCE_CONTINUE;
}

static void ready(Bus *bus, GSourceFunc callback, gpointer data) {
    g_autoptr(GSource) source = g_idle_source_new();
    g_source_set_callback(source, callback, data, NULL);
    g_source_attach(source, bus->context);
}

static void dispatch_limits(void) {
    Bus *bus = g_new0(Bus, 1);
    bus->context = g_main_context_new();
    Burst burst = { .bus = bus };
    for (int i = 0; i < 64; i++) ready(bus, try_action, &burst);
    g_assert_cmpint(mikui_atspi_poll(bus, TRUE), ==, 1);
    g_assert_cmpuint(mikui_atspi_request(bus, 0)->kind, ==, ASK_PRESS);
    g_assert_cmpuint(mikui_atspi_request(bus, 0)->id, ==, 1);
    g_assert_cmpint(burst.calls, ==, 64);
    g_assert_cmpint(burst.accepted, ==, 1);

    int iterations = 0;
    ready(bus, repeat, &iterations);
    g_assert_cmpint(mikui_atspi_poll(bus, TRUE), ==, 0);
    g_assert_cmpint(iterations, ==, 32);
    mikui_atspi_close(bus);
}

static void change_owner(Bus *bus, GDBusConnection *client, gboolean acquire) {
    g_autoptr(GVariant) reply = g_dbus_connection_call_sync(client, "org.freedesktop.DBus",
        "/org/freedesktop/DBus", "org.freedesktop.DBus", acquire ? "RequestName" : "ReleaseName",
        acquire ? g_variant_new("(su)", REGISTRY, 0u) : g_variant_new("(s)", REGISTRY),
        G_VARIANT_TYPE("(u)"), G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
    g_assert_nonnull(reply);
    const char *expected = acquire ? g_dbus_connection_get_unique_name(client) : NULL;
    for (int i = 0; i < 1000; i++) {
        dispatch_pending(bus);
        g_autofree char *owner = g_dbus_proxy_get_name_owner(bus->registry);
        if (!g_strcmp0(owner, expected)) return;
        g_usleep(1000);
    }
    g_error("Registry owner did not change");
}

static void denied(Bus *bus, const char *sender, const char *path, const char *interface,
                   const char *key, GVariant *value) {
    g_autoptr(GError) error = NULL;
    int before = bus->app_id;
    g_assert_false(set_property(bus->connection, sender, path, interface, key, value, &error, bus));
    g_assert_error(error, G_DBUS_ERROR, G_DBUS_ERROR_ACCESS_DENIED);
    g_assert_cmpint(bus->app_id, ==, before);
}

static void registry_assignment(void) {
    Bus *bus = g_new0(Bus, 1);
    bus->context = g_main_context_new();
    own_connection(bus, connect_bus(bus->context));
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus)); // as attach does, before exposing
    g_main_context_push_thread_default(bus->context);
    bus->registry = registry_proxy(bus->connection);
    g_main_context_pop_thread_default(bus->context);
    g_assert_nonnull(bus->registry);
    GDBusConnection *first = connect_bus(bus->context);
    GDBusConnection *second = connect_bus(bus->context);
    const char *a = g_dbus_connection_get_unique_name(first);
    const char *b = g_dbus_connection_get_unique_name(second);
    g_autoptr(GVariant) id = g_variant_ref_sink(g_variant_new_int32(42));
    g_autoptr(GVariant) wrong = g_variant_ref_sink(g_variant_new_uint32(7));
    denied(bus, a, ROOT, APPLICATION, "Id", id);
    change_owner(bus, first, TRUE);
    denied(bus, NULL, ROOT, APPLICATION, "Id", id);
    denied(bus, REGISTRY, ROOT, APPLICATION, "Id", id);
    denied(bus, b, ROOT, APPLICATION, "Id", id);
    denied(bus, a, BASE "/n0", APPLICATION, "Id", id);
    denied(bus, a, ROOT, ACCESSIBLE, "Id", id);
    denied(bus, a, ROOT, APPLICATION, "Name", id);
    denied(bus, a, ROOT, APPLICATION, "Id", wrong);
    g_assert_true(set_property(bus->connection, a, ROOT, APPLICATION, "Id", id, NULL, bus));
    g_assert_cmpint(bus->app_id, ==, 42);
    change_owner(bus, first, FALSE);
    denied(bus, a, ROOT, APPLICATION, "Id", id);
    change_owner(bus, second, TRUE);
    g_autoptr(GVariant) next = g_variant_ref_sink(g_variant_new_int32(43));
    denied(bus, a, ROOT, APPLICATION, "Id", next);
    g_assert_true(set_property(bus->connection, b, ROOT, APPLICATION, "Id", next, NULL, bus));
    g_assert_cmpint(bus->app_id, ==, 43);
    g_dbus_connection_close_sync(first, NULL, NULL);
    g_dbus_connection_close_sync(second, NULL, NULL);
    g_object_unref(first);
    g_object_unref(second);
    int iterations = 0;
    ready(bus, repeat, &iterations);
    int before = g_atomic_int_get(&finalized);
    g_object_weak_ref(G_OBJECT(bus->connection), on_finalize, NULL);
    gint64 started = g_get_monotonic_time();
    mikui_atspi_close(bus);
    // A source that never stops must not keep close from finishing: the waits
    // end on completions and the final drain is capped (see dispatch-limits).
    g_assert_cmpint(g_get_monotonic_time() - started, <, 1500 * 1000);
    for (int i = 0; i < 400 && g_atomic_int_get(&finalized) != before + 1; i++)
        g_usleep(5000);
    g_assert_cmpint(g_atomic_int_get(&finalized), ==, before + 1);
}

typedef struct { GPtrArray *seen; } Seen;

// signal_subscribe sends AddMatch without waiting. The daemon handles messages
// in order, so a round trip proves the matches are installed before any emit.
static void settle(GDBusConnection *peer) {
    g_autoptr(GVariant) reply = g_dbus_connection_call_sync(peer, "org.freedesktop.DBus",
        "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetId", NULL, NULL,
        G_DBUS_CALL_FLAGS_NONE, 5000, NULL, NULL);
    g_assert_nonnull(reply);
}

static void on_signal(GDBusConnection *connection, const char *sender, const char *path,
                      const char *interface, const char *name, GVariant *parameters,
                      gpointer data) {
    Seen *seen = data;
    if (EQ(interface, ATSPI_DBUS_INTERFACE_CACHE)) {
        g_ptr_array_add(seen->seen, g_strdup(name));
        return;
    }
    const char *detail;
    int state;
    g_variant_get_child(parameters, 0, "&s", &detail);
    g_variant_get_child(parameters, 1, "i", &state);
    // A changed attribute is named, with its new value.
    if (EQ(name, "AttributesChanged")) {
        g_autoptr(GVariant) value = NULL;
        g_variant_get_child(parameters, 3, "v", &value);
        g_ptr_array_add(seen->seen, g_strdup_printf("%s:%s:%s:%s", name, detail,
            g_variant_get_string(value, NULL), path));
        return;
    }
    g_ptr_array_add(seen->seen, g_strdup_printf("%s:%s:%d:%s", name,
        EQ(name, "StateChanged") ? detail : "", state, path));
}

// A close after the tree was withdrawn and before a successful redraw still
// deactivates the frame that announced activation, exactly once and in order.
static void close_after_withdrawal(void) {
    Bus *bus = g_new0(Bus, 1);
    bus->title = g_strdup("Test"); // The root name compares as a string.
    bus->context = g_main_context_new();
    own_connection(bus, connect_bus(bus->context));
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus)); // as attach does, before exposing
    GDBusConnection *peer = connect_bus(g_main_context_default());
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint object = g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_EVENT_OBJECT,
        "StateChanged", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL);
    guint window = g_dbus_connection_signal_subscribe(peer, NULL, "org.a11y.atspi.Event.Window",
        NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL);
    settle(peer);
    const int32_t bounds[4] = { 0, 0, 10, 10 };
    mikui_atspi_begin(bus);
    add_node(bus, 0, 0, "w", "", 0, bounds, 0, 0, 0, 0, 0, 1);
    mikui_atspi_commit(bus);
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus); // Withdrawn: no frame remains in the published tree.
    g_assert_null(frame_of(bus->order));
    g_assert_true(bus->announced_active);
    mikui_atspi_close(bus);
    for (int i = 0; i < 200 && seen.seen->len < 2; i++) {
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(5000);
    }
    g_assert_cmpuint(seen.seen->len, ==, 2);
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 0), ==, "StateChanged:active:0:" BASE "/n0");
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 1), ==, "Deactivate::0:" BASE "/n0");
    g_dbus_connection_signal_unsubscribe(peer, object);
    g_dbus_connection_signal_unsubscribe(peer, window);
    g_dbus_connection_close_sync(peer, NULL, NULL);
    g_object_unref(peer);
    g_ptr_array_unref(seen.seen);
}

static gboolean wait_seen(Seen *seen, guint count) {
    for (int i = 0; i < 200 && seen->seen->len < count; i++) {
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(5000);
    }
    return seen->seen->len >= count;
}

// The tree, then activation, then focus: a client learns the objects and the
// active window before it hears which control gained focus, on first activation
// and again after a withdrawn tree is restored (which must not re-activate).
static void activation_before_focus(void) {
    Bus *bus = g_new0(Bus, 1);
    bus->title = g_strdup("Test"); // The root name compares as a string.
    bus->context = g_main_context_new();
    own_connection(bus, connect_bus(bus->context));
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus)); // as attach does, before exposing
    GDBusConnection *peer = connect_bus(g_main_context_default());
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint ids[3] = {
        g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_EVENT_OBJECT,
            "StateChanged", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
        g_dbus_connection_signal_subscribe(peer, NULL, "org.a11y.atspi.Event.Window",
            NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
        g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_CACHE,
            "AddAccessible", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
    };
    settle(peer);
    const int32_t bounds[4] = { 0, 0, 10, 10 };
    // Frame (id 0) with one button (id 1); frame inactive, nothing focused.
    mikui_atspi_begin(bus);
    add_node(bus, 0, 0, "w", "", 0, bounds, 0, 0, 0, 0, 0, 0);
    add_node(bus, 1, 0, "b", "", 3, bounds, 0, 1, 1, 0, 0, 0);
    mikui_atspi_commit(bus);
    mikui_atspi_begin(bus);
    add_node(bus, 0, 0, "w", "", 0, bounds, 0, 0, 0, 0, 0, 1);
    add_node(bus, 1, 0, "b", "", 3, bounds, 0, 1, 1, 1, 0, 0);
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_assert_true(wait_seen(&seen, 3));
    g_assert_cmpuint(seen.seen->len, ==, 3);
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 0), ==, "StateChanged:active:1:" BASE "/n0");
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 1), ==, "Activate::0:" BASE "/n0");
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 2), ==, "StateChanged:focused:1:" BASE "/n1");

    // Withdraw, then restore with the window still active and the button focused.
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_ptr_array_set_size(seen.seen, 0);
    mikui_atspi_begin(bus);
    add_node(bus, 0, 0, "w", "", 0, bounds, 0, 0, 0, 0, 0, 1);
    add_node(bus, 1, 0, "b", "", 3, bounds, 0, 1, 1, 1, 0, 0);
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_assert_true(wait_seen(&seen, 3));
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen.seen->len, ==, 3);
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 0), ==, "AddAccessible");
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 1), ==, "AddAccessible");
    g_assert_cmpstr(g_ptr_array_index(seen.seen, 2), ==, "StateChanged:focused:1:" BASE "/n1");
    mikui_atspi_close(bus);
    for (int i = 0; i < 3; i++) g_dbus_connection_signal_unsubscribe(peer, ids[i]);
    g_dbus_connection_close_sync(peer, NULL, NULL);
    g_object_unref(peer);
    g_ptr_array_unref(seen.seen);
}

// The production bridge seeds a root-only tree before the first window exists.
// The first published frame must announce its tree, then activation, then focus.
static void first_publication(void) {
    Bus *bus = g_new0(Bus, 1);
    bus->title = g_strdup("Test");
    bus->context = g_main_context_new();
    own_connection(bus, connect_bus(bus->context));
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus)); // as attach does, before exposing
    GDBusConnection *peer = connect_bus(g_main_context_default());
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint ids[3] = {
        g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_EVENT_OBJECT,
            "StateChanged", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
        g_dbus_connection_signal_subscribe(peer, NULL, "org.a11y.atspi.Event.Window",
            NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
        g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_CACHE,
            "AddAccessible", NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL),
    };
    settle(peer);
    const int32_t bounds[4] = { 0, 0, 10, 10 };
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus); // Root only.
    mikui_atspi_begin(bus);
    add_node(bus, 0, 0, "w", "", 0, bounds, 0, 0, 0, 0, 0, 1);
    add_node(bus, 1, 0, "b", "", 3, bounds, 0, 1, 1, 1, 0, 0);
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_assert_true(wait_seen(&seen, 5));
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen.seen->len, ==, 5);
    const char *expected[] = { "AddAccessible", "AddAccessible",
        "StateChanged:active:1:" BASE "/n0", "Activate::0:" BASE "/n0",
        "StateChanged:focused:1:" BASE "/n1" };
    for (guint i = 0; i < 5; i++)
        g_assert_cmpstr(g_ptr_array_index(seen.seen, i), ==, expected[i]);
    mikui_atspi_close(bus);
    for (int i = 0; i < 3; i++) g_dbus_connection_signal_unsubscribe(peer, ids[i]);
    g_dbus_connection_close_sync(peer, NULL, NULL);
    g_object_unref(peer);
    g_ptr_array_unref(seen.seen);
}

// A peer that never reads must not stall owner-thread teardown of an active
// window, whether or not the attachment is registered with the registry. The
// whole close shares one budget, and the connection must still be finalized.
typedef struct { int fd; volatile gint unembed; } Drain;

static int failing_dup(int fd) {
    errno = EMFILE;
    return -1;
}

static GThread *failing_spawn(GThreadFunc function, gpointer data) { return NULL; }

static void exhaust_descriptors(void) {
    while (open("/dev/null", O_RDONLY | O_CLOEXEC) >= 0) {}
}

static int open_descriptors(void) {
    int count = 0;
    DIR *dir = opendir("/proc/self/fd");
    while (dir && readdir(dir)) count++;
    if (dir) closedir(dir);
    return count;
}

// Reads everything the bridge sends and records when Unembed arrives, but
// never replies, like a registry that accepted the call and went silent.
static gpointer drain_peer(gpointer data) {
    Drain *drain = data;
    char window[4096];
    gsize kept = 0;
    ssize_t n;
    while ((n = read(drain->fd, window + kept, sizeof window - kept)) > 0) {
        kept += n;
        if (memmem(window, kept, "Unembed", 7)) g_atomic_int_set(&drain->unembed, 1);
        if (kept > 16) { memmove(window, window + kept - 16, 16); kept = 16; }
    }
    return NULL;
}

enum { NO_FAULT, DUP_FAILS, THREAD_FAILS, FULL_TABLE, LATE_CLOSE, FULL_TABLE_LATE };

static void wait_finalized(int before) {
    for (int i = 0; i < 800 && g_atomic_int_get(&finalized) != before + 1; i++)
        g_usleep(5000);
    g_assert_cmpint(g_atomic_int_get(&finalized), ==, before + 1);
}

// A bridge whose transport is a socketpair, so the peer can stall. The
// teardown owner is acquired as attach does, before anything is registered.
static void stalled_close_case(gboolean registered, gboolean draining, int fault) {
    int baseline = open_descriptors();
    int pair[2];
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_STREAM, 0, pair), ==, 0);
    int small = 4096;
    setsockopt(pair[0], SOL_SOCKET, SO_SNDBUF, &small, sizeof small);
    GSocket *socket = g_socket_new_from_fd(pair[0], NULL);
    GSocketConnection *stream = g_socket_connection_factory_create_connection(socket);
    g_object_unref(socket);
    Bus *bus = g_new0(Bus, 1);
    int unembeds = 0;
    bus->unembeds = &unembeds;
    if (fault == DUP_FAILS) bus->dup_fd = failing_dup;
    if (fault == THREAD_FAILS) bus->spawn = failing_spawn;
    if (fault == LATE_CLOSE || fault == FULL_TABLE_LATE) { // give up at 100 ms; callback at 400 ms
        bus->hard_us = 100 * 1000;
        bus->close_delay_us = 400 * 1000;
    }
    bus->title = g_strdup("Test");
    bus->context = g_main_context_new();
    g_main_context_push_thread_default(bus->context);
    own_connection(bus, g_dbus_connection_new_sync(G_IO_STREAM(stream), NULL,
        G_DBUS_CONNECTION_FLAGS_NONE, NULL, NULL, NULL));
    g_main_context_pop_thread_default(bus->context);
    g_object_unref(stream);
    g_assert_nonnull(bus->connection);
    int before = g_atomic_int_get(&finalized);
    g_object_weak_ref(G_OBJECT(bus->connection), on_finalize, NULL);
    Drain drain = { .fd = pair[1] };
    GThread *peer = draining ? g_thread_new("drain", drain_peer, &drain) : NULL;
    gboolean acquired = teardown_acquire(bus);
    if (fault == DUP_FAILS || fault == THREAD_FAILS) {
        // Attachment fails cleanly and never exposes a half-built bridge.
        g_assert_false(acquired);
        g_assert_false(bus->td_ready);
        alarm(30);
        gint64 started = g_get_monotonic_time();
        abort_attach(bus);
        g_assert_cmpint(g_get_monotonic_time() - started, <, 400 * 1000);
        alarm(0);
        wait_finalized(before);
        if (peer) g_thread_join(peer);
        g_assert_cmpint(unembeds, ==, 0);
        close(pair[1]);
        for (int i = 0; i < 400 && open_descriptors() != baseline; i++) g_usleep(5000);
        g_assert_cmpint(open_descriptors(), ==, baseline);
        return;
    }
    g_assert_true(acquired);
    if (registered) {
        static const GDBusSubtreeVTable subtree = {
            .enumerate = enumerate, .introspect = introspect, .dispatch = dispatch
        };
        static const GDBusInterfaceVTable cache = { .method_call = method_call };
        bus->info = g_dbus_node_info_new_for_xml(xml, NULL);
        mikui_atspi_begin(bus);
        mikui_atspi_commit(bus);
        g_main_context_push_thread_default(bus->context);
        bus->registration = g_dbus_connection_register_subtree(bus->connection, BASE,
            &subtree, G_DBUS_SUBTREE_FLAGS_DISPATCH_TO_UNENUMERATED_NODES, bus, NULL, NULL);
        bus->cache_registration = g_dbus_connection_register_object(bus->connection, CACHE,
            g_dbus_node_info_lookup_interface(bus->info, ATSPI_DBUS_INTERFACE_CACHE),
            &cache, bus, NULL, NULL);
        g_main_context_pop_thread_default(bus->context);
        g_assert_true(bus->registration && bus->cache_registration);
        // Embedded: close must Unembed, whose reply the silent peer never sends.
        bus->desktop = g_variant_ref_sink(g_variant_new("(so)", ":1.0", ROOT));
    }
    bus->announced_active = TRUE;
    bus->active_path = g_strdup(BASE "/n0");
    g_autofree char *big = g_strnfill(4096, 'x');
    for (int i = 0; i < (draining ? 0 : 512); i++)
        g_dbus_connection_emit_signal(bus->connection, NULL, BASE "/n0",
            ATSPI_DBUS_INTERFACE_EVENT_OBJECT, "PropertyChange",
            g_variant_new("(siiva{sv})", "accessible-name", 0, 0, g_variant_new_string(big), NULL),
            NULL);
    // Exhaustion after attachment: close may no longer create a descriptor or thread.
    if (fault == FULL_TABLE || fault == FULL_TABLE_LATE) exhaust_descriptors();
    alarm(30); // A regression hangs here; fail the process instead of the suite.
    gint64 start = g_get_monotonic_time();
    mikui_atspi_close(bus); // bus is released by close or, if late, by its teardown thread
    gint64 elapsed = g_get_monotonic_time() - start;
    alarm(0);
    if (registered) g_assert_cmpint(unembeds, ==, 1);
    // The thread cuts the wait 500 ms after close begins; allow a margin.
    g_assert_cmpint(elapsed, <, 1500 * 1000);
    if (draining && (fault == NO_FAULT || fault == FULL_TABLE))
        g_assert_cmpint(elapsed, >=, 400 * 1000);
    if (fault == LATE_CLOSE || fault == FULL_TABLE_LATE)
        g_assert_cmpint(elapsed, <, 400 * 1000); // returned before the callback
    wait_finalized(before);
    if (peer) {
        g_thread_join(peer); // EOF after the shutdown ends the reader
        g_assert_cmpint(g_atomic_int_get(&drain.unembed), ==, 1);
    }
    close(pair[1]);
    if (fault != FULL_TABLE && fault != FULL_TABLE_LATE) {
        for (int i = 0; i < 400 && open_descriptors() != baseline; i++) g_usleep(5000);
        g_assert_cmpint(open_descriptors(), ==, baseline); // no stranded wakeup or socket
    }
}

static void stalled_close(void) { stalled_close_case(FALSE, FALSE, NO_FAULT); }
static void stalled_registered_close(void) { stalled_close_case(TRUE, FALSE, NO_FAULT); }
static void unembed_unanswered(void) { stalled_close_case(TRUE, TRUE, NO_FAULT); }
static void acquire_dup_fails(void) { stalled_close_case(TRUE, TRUE, DUP_FAILS); }
static void acquire_thread_fails(void) { stalled_close_case(TRUE, TRUE, THREAD_FAILS); }
static void late_close_callback(void) { stalled_close_case(TRUE, TRUE, LATE_CLOSE); }

// Attaching to the real session bus with acquisition failing returns NULL and
// leaves no descriptor behind.
static void attach_fails(int fault) {
    int baseline = open_descriptors();
    Bus *bus = g_new0(Bus, 1);
    if (fault == DUP_FAILS) bus->dup_fd = failing_dup;
    if (fault == THREAD_FAILS) bus->spawn = failing_spawn;
    alarm(30);
    g_assert_null(attach(bus, "Test"));
    alarm(0);
    for (int i = 0; i < 400 && open_descriptors() != baseline; i++) g_usleep(5000);
    g_assert_cmpint(open_descriptors(), ==, baseline);
}
static void attach_dup_fails(void) { attach_fails(DUP_FAILS); }
static void attach_thread_fails(void) { attach_fails(THREAD_FAILS); }

// The indexes of the role table that the overlay tests use.
enum {
    FRAME, PANEL, LABEL, BUTTON, PROGRESS, MENU, MENU_BAR, MENU_ITEM, CHECK_ITEM,
    RADIO_ITEM, LIST_BOX, LIST_ITEM, COMBO_BOX, DIALOG, ALERT, TOOL_TIP, LINK,
    LANDMARK, NOTIFICATION, STATUS_BAR, HEADING, IMAGE, ENTRY, PASSWORD,
};

static void add(Bus *bus, MikuiAtspiNode node) {
    if (!node.name) node.name = "";
    if (!node.description) node.description = "";
    mikui_atspi_add(bus, &node);
}

#define AT(x, y, w, h) .bounds = { x, y, w, h }

// A bridge on the session bus with its objects registered, as attach does, and
// no registry: a client on a second connection reads it.
static Bus *export_on(GMainContext *context, GDBusConnection *connection) {
    static const GDBusSubtreeVTable subtree = {
        .enumerate = enumerate, .introspect = introspect, .dispatch = dispatch
    };
    static const GDBusInterfaceVTable cache = { .method_call = method_call };
    Bus *bus = g_new0(Bus, 1);
    bus->title = g_strdup("Test");
    bus->context = context;
    own_connection(bus, connection);
    g_assert_nonnull(bus->connection);
    g_assert_true(teardown_acquire(bus));
    bus->info = g_dbus_node_info_new_for_xml(xml, NULL);
    g_assert_nonnull(bus->info);
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus);
    g_main_context_push_thread_default(bus->context);
    bus->registration = g_dbus_connection_register_subtree(bus->connection, BASE,
        &subtree, G_DBUS_SUBTREE_FLAGS_DISPATCH_TO_UNENUMERATED_NODES, bus, NULL, NULL);
    bus->cache_registration = g_dbus_connection_register_object(bus->connection, CACHE,
        g_dbus_node_info_lookup_interface(bus->info, ATSPI_DBUS_INTERFACE_CACHE),
        &cache, bus, NULL, NULL);
    g_main_context_pop_thread_default(bus->context);
    g_assert_true(bus->registration && bus->cache_registration);
    bus->desktop = g_variant_ref_sink(g_variant_new("(so)", "", ATSPI_DBUS_PATH_NULL));
    return bus;
}

static Bus *exported(GDBusConnection **peer) {
    GMainContext *context = g_main_context_new();
    Bus *bus = export_on(context, connect_bus(context));
    *peer = connect_bus(g_main_context_default());
    g_assert_nonnull(*peer);
    return bus;
}

static GDBusConnection *peer_end(int fd) {
    g_autoptr(GSocket) socket = g_socket_new_from_fd(fd, NULL);
    g_assert_nonnull(socket);
    g_autoptr(GSocketConnection) stream =
        g_socket_connection_factory_create_connection(socket);
    GDBusConnection *connection = g_dbus_connection_new_sync(G_IO_STREAM(stream), NULL,
        G_DBUS_CONNECTION_FLAGS_NONE, NULL, NULL, NULL);
    g_assert_nonnull(connection);
    return connection;
}

// As `exported`, with the client on a link of its own: no daemon is needed.
static Bus *paired(GDBusConnection **peer) {
    int pair[2];
    g_assert_cmpint(socketpair(AF_UNIX, SOCK_STREAM, 0, pair), ==, 0);
    GMainContext *context = g_main_context_new();
    g_main_context_push_thread_default(context);
    GDBusConnection *connection = peer_end(pair[0]);
    g_main_context_pop_thread_default(context);
    Bus *bus = export_on(context, connection);
    *peer = peer_end(pair[1]);
    return bus;
}

static void unexport(Bus *bus, GDBusConnection *peer) {
    g_clear_pointer(&bus->desktop, g_variant_unref); // nothing to unembed
    mikui_atspi_close(bus);
    g_dbus_connection_close_sync(peer, NULL, NULL);
    g_object_unref(peer);
}

typedef struct { GVariant *value; GError *error; gboolean done; } Reply;

static void on_reply(GObject *source, GAsyncResult *result, gpointer data) {
    Reply *reply = data;
    reply->value = g_dbus_connection_call_finish(G_DBUS_CONNECTION(source), result,
                                                 &reply->error);
    reply->done = TRUE;
}

// The action the last calls asked for, and its object.
static int asked;
static uint64_t asked_of;

// Every call that was taken, in order, as "kind id start end length text", and
// what a write is answered with.
static GPtrArray *taken;
static gboolean accepts = TRUE;

// Poll once and answer what was taken, as bridge.rs does.
static void take(Bus *bus) {
    int count = mikui_atspi_poll(bus, TRUE);
    for (int i = 0; i < count; i++) {
        const MikuiAtspiRequest *request = mikui_atspi_request(bus, i);
        if (request->kind == ASK_FOCUS || request->kind == ASK_PRESS) {
            asked = request->kind;
            asked_of = request->id;
        }
        if (taken)
            g_ptr_array_add(taken, g_strdup_printf("%u %u %d %d %d %s", request->kind,
                (guint)request->id, request->start, request->end, request->length,
                request->text ? request->text : ""));
        mikui_atspi_answer(bus, i, accepts);
    }
}

static void send_call(Bus *bus, GDBusConnection *peer, const char *path, const char *interface,
                 const char *method, GVariant *args, Reply *reply) {
    const char *name = unique(bus); // A bare peer link has none.
    g_dbus_connection_call(peer, *name ? name : NULL, path, interface, method, args, NULL,
        G_DBUS_CALL_FLAGS_NONE, 5000, NULL, on_reply, reply);
}

// A client's call. The bridge answers on this thread, so both sides are pumped.
static Reply call_bus(Bus *bus, GDBusConnection *peer, const char *path,
                      const char *interface, const char *method, GVariant *args) {
    Reply reply = { 0 };
    send_call(bus, peer, path, interface, method, args, &reply);
    while (!reply.done) {
        take(bus);
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(1000);
    }
    return reply;
}

static GVariant *ask(Bus *bus, GDBusConnection *peer, const char *path,
                     const char *interface, const char *method, GVariant *args) {
    Reply reply = call_bus(bus, peer, path, interface, method, args);
    g_assert_no_error(reply.error);
    return reply.value;
}

#define NODE(n) BASE "/n" #n

static guint role_of(Bus *bus, GDBusConnection *peer, const char *path, const char *name) {
    g_autoptr(GVariant) role = ask(bus, peer, path, ACCESSIBLE, "GetRole", NULL);
    g_autoptr(GVariant) said = ask(bus, peer, path, ACCESSIBLE, "GetRoleName", NULL);
    const char *given;
    guint number;
    g_variant_get(said, "(&s)", &given);
    g_assert_cmpstr(given, ==, name);
    g_variant_get(role, "(u)", &number);
    return number;
}

static guint64 states_of(Bus *bus, GDBusConnection *peer, const char *path) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, ACCESSIBLE, "GetState", NULL);
    g_autoptr(GVariant) words = g_variant_get_child_value(reply, 0);
    guint32 low, high;
    g_variant_get_child(words, 0, "u", &low);
    g_variant_get_child(words, 1, "u", &high);
    return (guint64)high << 32 | low;
}

static gboolean has(guint64 bits, guint state) {
    return (bits >> state) & 1;
}

// The relations as "type:path,path;" in the order given.
static char *relations_of(Bus *bus, GDBusConnection *peer, const char *path) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, ACCESSIBLE, "GetRelationSet", NULL);
    g_autoptr(GVariant) set = g_variant_get_child_value(reply, 0);
    GString *out = g_string_new(NULL);
    GVariantIter relations;
    g_variant_iter_init(&relations, set);
    guint type;
    GVariantIter *targets;
    while (g_variant_iter_loop(&relations, "(ua(so))", &type, &targets)) {
        g_string_append_printf(out, "%u:", type);
        const char *name, *object;
        while (g_variant_iter_loop(targets, "(&s&o)", &name, &object))
            g_string_append_printf(out, "%s,", object);
        g_string_append_c(out, ';');
    }
    return g_string_free(out, FALSE);
}

static char *attributes_of(Bus *bus, GDBusConnection *peer, const char *path) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, ACCESSIBLE, "GetAttributes", NULL);
    g_autoptr(GVariant) map = g_variant_get_child_value(reply, 0);
    return g_variant_print(map, FALSE);
}

static char *object_of(GVariant *reply) {
    const char *name, *object;
    g_variant_get(reply, "((&s&o))", &name, &object);
    return g_strdup(object);
}

static char *at_point(Bus *bus, GDBusConnection *peer, const char *path, int x, int y,
                      guint coords) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, COMPONENT, "GetAccessibleAtPoint",
        g_variant_new("(iiu)", x, y, coords));
    return object_of(reply);
}

static gboolean boolean(Bus *bus, GDBusConnection *peer, const char *path,
                        const char *interface, const char *method, GVariant *args) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, interface, method, args);
    gboolean value;
    g_variant_get(reply, "(b)", &value);
    return value;
}

// A menu with a check and a radio row, and a list box painted over part of it,
// read as a client reads them.
static void overlay_objects(void) {
    GDBusConnection *peer;
    Bus *bus = exported(&peer);
    const uint64_t described[] = { 8, 99 }; // 99 is in no frame
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 2, .role = BUTTON, .name = "Menu", AT(0, 100, 50, 20),
        .flags = EXPANDABLE | EXPANDED | HAS_POPUP, .controls = 1,
        .described_by = described, .described_len = 2 });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = MENU, AT(0, 0, 100, 60), .rank = 2 });
    add(bus, (MikuiAtspiNode){ .id = 3, .parent = 1, .role = CHECK_ITEM, .rank = 2,
        AT(0, 0, 100, 20), .flags = CHECKABLE | CHECKED });
    add(bus, (MikuiAtspiNode){ .id = 4, .parent = 1, .role = RADIO_ITEM, .rank = 2,
        AT(0, 20, 100, 20), .flags = CHECKABLE });
    add(bus, (MikuiAtspiNode){ .id = 5, .role = LIST_BOX, AT(50, 10, 100, 40), .rank = 5,
        .flags = LIST });
    add(bus, (MikuiAtspiNode){ .id = 6, .parent = 5, .role = LIST_ITEM, .rank = 5,
        AT(50, 10, 100, 20), .flags = SELECTABLE | SELECTED, .states = HAS_PRESS,
        .choose = CHOOSE_NOTHING });
    add(bus, (MikuiAtspiNode){ .id = 7, .parent = 5, .role = LIST_ITEM, .rank = 5,
        AT(50, 30, 100, 20), .flags = SELECTABLE, .states = HAS_PRESS,
        .choose = CHOOSE_PRESS });
    add(bus, (MikuiAtspiNode){ .id = 8, .role = TOOL_TIP, .name = "Tip" });
    add(bus, (MikuiAtspiNode){ .id = 9, .role = COMBO_BOX, .value = "Two\xc3\xa9" });
    add(bus, (MikuiAtspiNode){ .id = 10, .role = HEADING, .level = 3 });
    add(bus, (MikuiAtspiNode){ .id = 11, .role = LANDMARK });
    mikui_atspi_commit(bus);

    g_assert_cmpuint(role_of(bus, peer, NODE(1), "menu"), ==, ATSPI_ROLE_MENU);
    g_assert_cmpuint(role_of(bus, peer, NODE(3), "check menu item"), ==,
                     ATSPI_ROLE_CHECK_MENU_ITEM);
    g_assert_cmpuint(role_of(bus, peer, NODE(4), "radio menu item"), ==,
                     ATSPI_ROLE_RADIO_MENU_ITEM);
    g_assert_cmpuint(role_of(bus, peer, NODE(5), "list box"), ==, ATSPI_ROLE_LIST_BOX);
    g_assert_cmpuint(role_of(bus, peer, NODE(6), "list item"), ==, ATSPI_ROLE_LIST_ITEM);

    guint64 trigger = states_of(bus, peer, NODE(2));
    g_assert_true(has(trigger, ATSPI_STATE_EXPANDABLE) && has(trigger, ATSPI_STATE_EXPANDED) &&
                  has(trigger, ATSPI_STATE_HAS_POPUP));
    guint64 check = states_of(bus, peer, NODE(3)), radio = states_of(bus, peer, NODE(4));
    g_assert_true(has(check, ATSPI_STATE_CHECKABLE) && has(check, ATSPI_STATE_CHECKED));
    g_assert_true(has(radio, ATSPI_STATE_CHECKABLE) && !has(radio, ATSPI_STATE_CHECKED));
    g_assert_false(has(radio, ATSPI_STATE_SELECTABLE));
    guint64 chosen = states_of(bus, peer, NODE(6)), other = states_of(bus, peer, NODE(7));
    g_assert_true(has(chosen, ATSPI_STATE_SELECTABLE) && has(chosen, ATSPI_STATE_SELECTED));
    g_assert_true(has(other, ATSPI_STATE_SELECTABLE) && !has(other, ATSPI_STATE_SELECTED));
    g_assert_false(has(other, ATSPI_STATE_EXPANDABLE));

    g_autofree char *of_trigger = relations_of(bus, peer, NODE(2));
    g_autofree char *wanted_trigger = g_strdup_printf("%u:" NODE(1) ",;%u:" NODE(8) ",;",
        ATSPI_RELATION_CONTROLLER_FOR, ATSPI_RELATION_DESCRIBED_BY);
    g_assert_cmpstr(of_trigger, ==, wanted_trigger);
    g_autofree char *of_menu = relations_of(bus, peer, NODE(1));
    g_autofree char *wanted_menu = g_strdup_printf("%u:" NODE(2) ",;",
        ATSPI_RELATION_CONTROLLED_BY);
    g_assert_cmpstr(of_menu, ==, wanted_menu);
    g_autofree char *of_tip = relations_of(bus, peer, NODE(8));
    g_autofree char *wanted_tip = g_strdup_printf("%u:" NODE(2) ",;",
        ATSPI_RELATION_DESCRIPTION_FOR);
    g_assert_cmpstr(of_tip, ==, wanted_tip);

    g_autofree char *value = attributes_of(bus, peer, NODE(9));
    g_assert_cmpstr(value, ==, "{'valuetext': 'Two\xc3\xa9'}");
    g_autofree char *level = attributes_of(bus, peer, NODE(10));
    g_assert_cmpstr(level, ==, "{'level': '3'}");
    g_autofree char *landmark = attributes_of(bus, peer, NODE(11));
    g_assert_cmpstr(landmark, ==, "{'xml-roles': 'navigation'}");

    // The list alone has Selection: by GetInterfaces, introspection and cache.
    const char *paths[] = { NODE(5), NODE(1) };
    for (int i = 0; i < 2; i++) {
        g_autoptr(GVariant) names = ask(bus, peer, paths[i], ACCESSIBLE, "GetInterfaces", NULL);
        g_autofree char *listed = g_variant_print(names, FALSE);
        g_assert_cmpint(strstr(listed, SELECTION) != NULL, ==, i == 0);
        g_autoptr(GVariant) xml_reply = ask(bus, peer, paths[i],
            "org.freedesktop.DBus.Introspectable", "Introspect", NULL);
        const char *introspected;
        g_variant_get(xml_reply, "(&s)", &introspected);
        g_assert_cmpint(strstr(introspected, SELECTION) != NULL, ==, i == 0);
    }
    g_autoptr(GVariant) cached = ask(bus, peer, CACHE, ATSPI_DBUS_INTERFACE_CACHE,
                                     "GetItems", NULL);
    g_autofree char *items = g_variant_print(cached, FALSE);
    char *first = strstr(items, SELECTION);
    g_assert_nonnull(first);
    g_assert_null(strstr(first + 1, SELECTION));
    Reply refused = call_bus(bus, peer, NODE(1), SELECTION, "SelectChild",
                             g_variant_new("(i)", 0));
    g_assert_nonnull(refused.error);
    g_clear_error(&refused.error);

    g_autoptr(GVariant) count = ask(bus, peer, NODE(5), "org.freedesktop.DBus.Properties",
        "Get", g_variant_new("(ss)", SELECTION, "NSelectedChildren"));
    g_autoptr(GVariant) boxed = NULL;
    g_variant_get(count, "(v)", &boxed);
    g_assert_cmpint(g_variant_get_int32(boxed), ==, 1);
    g_autoptr(GVariant) selected = ask(bus, peer, NODE(5), SELECTION, "GetSelectedChild",
                                       g_variant_new("(i)", 0));
    g_autofree char *selected_path = object_of(selected);
    g_assert_cmpstr(selected_path, ==, NODE(6));
    g_autoptr(GVariant) none = ask(bus, peer, NODE(5), SELECTION, "GetSelectedChild",
                                   g_variant_new("(i)", 1));
    g_autofree char *none_path = object_of(none);
    g_assert_cmpstr(none_path, ==, ATSPI_DBUS_PATH_NULL);
    g_assert_true(boolean(bus, peer, NODE(5), SELECTION, "IsChildSelected",
                          g_variant_new("(i)", 0)));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "IsChildSelected",
                           g_variant_new("(i)", -1)));
    asked = 0;
    g_assert_true(boolean(bus, peer, NODE(5), SELECTION, "SelectChild",
                          g_variant_new("(i)", 0)));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "SelectChild",
                           g_variant_new("(i)", 2)));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "DeselectChild",
                           g_variant_new("(i)", 0)));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "DeselectSelectedChild",
                           g_variant_new("(i)", 0)));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "SelectAll", NULL));
    g_assert_false(boolean(bus, peer, NODE(5), SELECTION, "ClearSelection", NULL));
    g_assert_cmpint(asked, ==, 0);
    g_assert_true(boolean(bus, peer, NODE(5), SELECTION, "SelectChild",
                          g_variant_new("(i)", 1)));
    g_assert_cmpint(asked, ==, 2);
    g_assert_cmpuint(asked_of, ==, 7);

    // Over the menu's first row the list box is painted on top.
    g_autofree char *over = at_point(bus, peer, NODE(0), 60, 15, ATSPI_COORD_TYPE_WINDOW);
    g_assert_cmpstr(over, ==, NODE(6));
    g_autofree char *beside = at_point(bus, peer, NODE(0), 10, 5, ATSPI_COORD_TYPE_WINDOW);
    g_assert_cmpstr(beside, ==, NODE(3));
    g_autofree char *inside = at_point(bus, peer, NODE(3), 10, 5, ATSPI_COORD_TYPE_PARENT);
    g_assert_cmpstr(inside, ==, NODE(3));
    g_autofree char *screen = at_point(bus, peer, NODE(0), 60, 15, ATSPI_COORD_TYPE_SCREEN);
    g_assert_cmpstr(screen, ==, ATSPI_DBUS_PATH_NULL);
    g_autofree char *outside = at_point(bus, peer, NODE(0), 500, 500, ATSPI_COORD_TYPE_WINDOW);
    g_assert_cmpstr(outside, ==, ATSPI_DBUS_PATH_NULL);
    g_assert_true(boolean(bus, peer, NODE(6), COMPONENT, "Contains",
        g_variant_new("(iiu)", 60, 15, ATSPI_COORD_TYPE_WINDOW)));
    g_assert_false(boolean(bus, peer, NODE(6), COMPONENT, "Contains",
        g_variant_new("(iiu)", 60, 15, ATSPI_COORD_TYPE_SCREEN)));
    unexport(bus, peer);
}

static void assert_events(Bus *bus, Seen *seen, const char *const *expected, guint count) {
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_assert_true(wait_seen(seen, count));
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen->seen->len, ==, count);
    for (guint i = 0; i < count; i++)
        g_assert_cmpstr(g_ptr_array_index(seen->seen, i), ==, expected[i]);
    g_ptr_array_set_size(seen->seen, 0);
}

static void frame_with_trigger(Bus *bus, uint32_t flags, uint32_t states) {
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = BUTTON, .flags = flags, .states = states });
}

// A popup that opens and closes, then what a frame only says: a role, a choice
// and an alert, which the caller flags on one frame.
static void overlay_events(void) {
    GDBusConnection *peer;
    Bus *bus = exported(&peer);
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint object = g_dbus_connection_signal_subscribe(peer, NULL,
        ATSPI_DBUS_INTERFACE_EVENT_OBJECT, NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE,
        on_signal, &seen, NULL);
    guint cache = g_dbus_connection_signal_subscribe(peer, NULL, ATSPI_DBUS_INTERFACE_CACHE,
        NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE, on_signal, &seen, NULL);
    settle(peer);
    const uint32_t closed = EXPANDABLE | HAS_POPUP;
    mikui_atspi_begin(bus);
    frame_with_trigger(bus, closed, IS_FOCUSED);
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_ptr_array_set_size(seen.seen, 0);

    mikui_atspi_begin(bus);
    frame_with_trigger(bus, closed | EXPANDED, 0);
    add(bus, (MikuiAtspiNode){ .id = 2, .role = MENU });
    add(bus, (MikuiAtspiNode){ .id = 3, .parent = 2, .role = MENU_ITEM, .states = IS_FOCUSED });
    mikui_atspi_commit(bus);
    const char *opened[] = {
        "StateChanged:focused:0:" NODE(1), "StateChanged:expanded:1:" NODE(1),
        // It had the focus without a focus route, so it loses that state too.
        "StateChanged:focusable:0:" NODE(1),
        "AddAccessible", "ChildrenChanged::1:" NODE(0),
        // The item's parent is new too: its cache item says where it hangs.
        "AddAccessible", "StateChanged:focused:1:" NODE(3),
    };
    assert_events(bus, &seen, opened, G_N_ELEMENTS(opened));

    mikui_atspi_begin(bus);
    frame_with_trigger(bus, closed, IS_FOCUSED);
    mikui_atspi_commit(bus);
    const char *shut[] = {
        "RemoveAccessible", "StateChanged:focused:0:" NODE(3),
        "RemoveAccessible", "ChildrenChanged::1:" NODE(0),
        "StateChanged:expanded:0:" NODE(1), "StateChanged:focusable:1:" NODE(1),
        "StateChanged:focused:1:" NODE(1),
    };
    assert_events(bus, &seen, shut, G_N_ELEMENTS(shut));

    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = COMBO_BOX, .flags = closed | SELECTION_CHANGED,
        .states = IS_FOCUSED });
    add(bus, (MikuiAtspiNode){ .id = 4, .role = NOTIFICATION, .name = "Careful", .announce = 2 });
    mikui_atspi_commit(bus);
    const char *alert[] = {
        "PropertyChange::0:" NODE(1), "AddAccessible", "ChildrenChanged::1:" NODE(0),
        "SelectionChanged::0:" NODE(1), "Announcement::2:" NODE(4),
    };
    assert_events(bus, &seen, alert, G_N_ELEMENTS(alert));

    // The next frame has the same alert and says nothing of it.
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = COMBO_BOX, .flags = closed,
        .states = IS_FOCUSED });
    add(bus, (MikuiAtspiNode){ .id = 4, .role = NOTIFICATION, .name = "Careful" });
    mikui_atspi_commit(bus);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen.seen->len, ==, 0);

    g_dbus_connection_signal_unsubscribe(peer, object);
    g_dbus_connection_signal_unsubscribe(peer, cache);
    unexport(bus, peer);
    g_ptr_array_unref(seen.seen);
}

// A list of several choices, whose chosen row is not its first child.
static void deselect_requests(void) {
    GDBusConnection *peer;
    Bus *bus = exported(&peer);
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = LIST_BOX, .flags = LIST | MULTISELECTABLE });
    add(bus, (MikuiAtspiNode){ .id = 2, .parent = 1, .role = LIST_ITEM, .flags = SELECTABLE,
        .states = HAS_PRESS, .choose = CHOOSE_PRESS | CHOOSE_NOTHING << DESELECT_SHIFT });
    add(bus, (MikuiAtspiNode){ .id = 3, .parent = 1, .role = LIST_ITEM,
        .flags = SELECTABLE | SELECTED, .states = HAS_PRESS,
        .choose = CHOOSE_NOTHING | CHOOSE_PRESS << DESELECT_SHIFT });
    mikui_atspi_commit(bus);

    // The method, its index, its answer and the object it presses.
    const struct { const char *method; int index; gboolean answer; uint64_t pressed; } calls[] = {
        { "DeselectChild", 1, TRUE, 3 },
        { "DeselectChild", 0, TRUE, 0 },
        { "DeselectChild", 2, FALSE, 0 },
        { "DeselectChild", -1, FALSE, 0 },
        { "DeselectSelectedChild", 0, TRUE, 3 },
        { "DeselectSelectedChild", 1, FALSE, 0 },
        { "DeselectSelectedChild", -1, FALSE, 0 },
        { "SelectChild", 0, TRUE, 2 },
        { "SelectChild", 1, TRUE, 0 },
    };
    for (guint i = 0; i < G_N_ELEMENTS(calls); i++) {
        asked = 0;
        asked_of = 0;
        g_assert_cmpint(boolean(bus, peer, NODE(1), SELECTION, calls[i].method,
            g_variant_new("(i)", calls[i].index)), ==, calls[i].answer);
        g_assert_cmpint(asked, ==, calls[i].pressed ? 2 : 0);
        g_assert_cmpuint(asked_of, ==, calls[i].pressed);
    }
    asked = 0;
    g_assert_false(boolean(bus, peer, NODE(1), SELECTION, "SelectAll", NULL));
    g_assert_false(boolean(bus, peer, NODE(1), SELECTION, "ClearSelection", NULL));
    g_assert_cmpint(asked, ==, 0);
    unexport(bus, peer);
}

// A combo box, two headings and a button that has the focus without a focus
// route, as one frame after another has them.
static void publish_attributes(Bus *bus, const char *chosen, uint32_t level,
                               const char *other, uint32_t states) {
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = COMBO_BOX, .value = chosen });
    add(bus, (MikuiAtspiNode){ .id = 2, .role = HEADING, .level = level });
    add(bus, (MikuiAtspiNode){ .id = 3, .role = COMBO_BOX, .value = other });
    add(bus, (MikuiAtspiNode){ .id = 4, .role = BUTTON, .states = states });
    mikui_atspi_commit(bus);
}

// A changed attribute is told of an object that stays, and FOCUSABLE follows
// the focus of an object without a focus route.
static void attribute_events(void) {
    GDBusConnection *peer;
    Bus *bus = exported(&peer);
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint object = g_dbus_connection_signal_subscribe(peer, NULL,
        ATSPI_DBUS_INTERFACE_EVENT_OBJECT, NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE,
        on_signal, &seen, NULL);
    settle(peer);
    publish_attributes(bus, "One", 2, "Gone", IS_FOCUSED);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_ptr_array_set_size(seen.seen, 0);
    g_assert_true(has(states_of(bus, peer, NODE(4)), ATSPI_STATE_FOCUSABLE));
    g_assert_false(boolean(bus, peer, NODE(4), COMPONENT, "GrabFocus", NULL));

    publish_attributes(bus, "Two", 3, NULL, 0);
    const char *changed[] = {
        "StateChanged:focused:0:" NODE(4),
        "AttributesChanged:valuetext:Two:" NODE(1),
        "AttributesChanged:level:3:" NODE(2),
        "AttributesChanged:valuetext::" NODE(3),
        "StateChanged:focusable:0:" NODE(4),
    };
    assert_events(bus, &seen, changed, G_N_ELEMENTS(changed));
    g_assert_false(has(states_of(bus, peer, NODE(4)), ATSPI_STATE_FOCUSABLE));

    // The same frame again says nothing.
    publish_attributes(bus, "Two", 3, NULL, 0);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen.seen->len, ==, 0);

    // With a focus route the object is focusable before and after the focus.
    publish_attributes(bus, "Two", 3, NULL, IS_FOCUSABLE);
    publish_attributes(bus, "Two", 3, NULL, IS_FOCUSABLE | IS_FOCUSED);
    const char *routed[] = {
        "StateChanged:focusable:1:" NODE(4), "StateChanged:focused:1:" NODE(4),
    };
    assert_events(bus, &seen, routed, G_N_ELEMENTS(routed));

    g_dbus_connection_signal_unsubscribe(peer, object);
    unexport(bus, peer);
    g_ptr_array_unref(seen.seen);
}

#define EDITOR_FLAGS (EDITABLE | SELECTABLE_TEXT | MULTI_LINE)

// An editor with a selection, and one with no text and none.
static void publish_editors(Bus *bus) {
    // a é space man joiner woman space x . \n z \n
    static const uint32_t words[] = { 0, 3, 7, 8, 9, 10, 11 };
    static const uint32_t paragraphs[] = { 0, 10, 12 };
    static const uint32_t start[] = { 0 };
    const MikuiAtspiText full = {
        .text = "a\xc3\xa9 \xf0\x9f\x91\xa8\xe2\x80\x8d\xf0\x9f\x91\xa9 x.\nz\n",
        .words = words, .words_len = G_N_ELEMENTS(words),
        .paragraphs = paragraphs, .paragraphs_len = G_N_ELEMENTS(paragraphs),
        .selection_start = 1, .selection_end = 3, .caret = 3 };
    const MikuiAtspiText empty = { .text = "", .words = start, .words_len = 1,
        .paragraphs = start, .paragraphs_len = 1 };
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = 1, .role = ENTRY, .editor = &full,
        .flags = EDITOR_FLAGS, AT(10, 20, 100, 30) });
    add(bus, (MikuiAtspiNode){ .id = 2, .role = PASSWORD, .editor = &empty,
        .flags = READ_ONLY | SELECTABLE_TEXT | SINGLE_LINE });
    add(bus, (MikuiAtspiNode){ .id = 3, .role = BUTTON, .states = HAS_PRESS });
    mikui_atspi_commit(bus);
}

// The reply of a call to the first editor, printed.
static char *text_of(Bus *bus, GDBusConnection *peer, const char *method, GVariant *args) {
    g_autoptr(GVariant) reply = ask(bus, peer, NODE(1), TEXT, method, args);
    return g_variant_print(reply, FALSE);
}

static void assert_reply(Bus *bus, GDBusConnection *peer, const char *method, GVariant *args,
                         const char *expected) {
    g_autofree char *said = text_of(bus, peer, method, args);
    g_assert_cmpstr(said, ==, expected);
}

// A part of the text, with where it starts and ends.
static void assert_part(Bus *bus, GDBusConnection *peer, const char *method, int offset,
                        guint kind, const char *expected, int start, int end) {
    g_autoptr(GVariant) reply = ask(bus, peer, NODE(1), TEXT, method,
        g_variant_new("(iu)", offset, kind));
    const char *part;
    int from, to;
    g_variant_get(reply, "(&sii)", &part, &from, &to);
    g_assert_cmpstr(part, ==, expected);
    g_assert_cmpint(from, ==, start);
    g_assert_cmpint(to, ==, end);
}

static void assert_slice(Bus *bus, GDBusConnection *peer, int start, int end,
                         const char *expected) {
    g_autoptr(GVariant) reply = ask(bus, peer, NODE(1), TEXT, "GetText",
        g_variant_new("(ii)", start, end));
    const char *part;
    g_variant_get(reply, "(&s)", &part);
    g_assert_cmpstr(part, ==, expected);
}

static int number_of(Bus *bus, GDBusConnection *peer, const char *path, const char *key) {
    g_autoptr(GVariant) reply = ask(bus, peer, path, "org.freedesktop.DBus.Properties", "Get",
        g_variant_new("(ss)", TEXT, key));
    g_autoptr(GVariant) boxed = NULL;
    g_variant_get(reply, "(v)", &boxed);
    return g_variant_get_int32(boxed);
}

static void text_reads(void) {
    GDBusConnection *peer;
    Bus *bus = paired(&peer);
    publish_editors(bus);
    g_assert_cmpint(number_of(bus, peer, NODE(1), "CharacterCount"), ==, 12);
    g_assert_cmpint(number_of(bus, peer, NODE(1), "CaretOffset"), ==, 3);
    g_assert_cmpint(number_of(bus, peer, NODE(2), "CharacterCount"), ==, 0);

    const char *whole = "a\xc3\xa9 \xf0\x9f\x91\xa8\xe2\x80\x8d\xf0\x9f\x91\xa9 x.\nz\n";
    assert_slice(bus, peer, 0, -1, whole);
    assert_slice(bus, peer, -5, 100, whole);
    assert_slice(bus, peer, 1, 3, "\xc3\xa9 ");
    assert_slice(bus, peer, 5, 2, "");
    assert_slice(bus, peer, G_MAXINT, -1, "");
    assert_slice(bus, peer, G_MININT, 1, "a");
    assert_reply(bus, peer, "GetCharacterAtOffset", g_variant_new("(i)", 1), "(233,)");
    assert_reply(bus, peer, "GetCharacterAtOffset", g_variant_new("(i)", 3), "(128104,)");
    assert_reply(bus, peer, "GetCharacterAtOffset", g_variant_new("(i)", -1), "(0,)");
    assert_reply(bus, peer, "GetCharacterAtOffset", g_variant_new("(i)", 12), "(0,)");
    assert_reply(bus, peer, "GetCharacterAtOffset", g_variant_new("(i)", G_MAXINT), "(0,)");

    const char *get = "GetStringAtOffset";
    assert_part(bus, peer, get, 4, ATSPI_TEXT_GRANULARITY_CHAR, "\xe2\x80\x8d", 4, 5);
    assert_part(bus, peer, get, 12, ATSPI_TEXT_GRANULARITY_CHAR, "", 12, 12);
    assert_part(bus, peer, get, 4, ATSPI_TEXT_GRANULARITY_WORD,
                "\xf0\x9f\x91\xa8\xe2\x80\x8d\xf0\x9f\x91\xa9 ", 3, 7);
    assert_part(bus, peer, get, -3, ATSPI_TEXT_GRANULARITY_WORD, "a\xc3\xa9 ", 0, 3);
    assert_part(bus, peer, get, 12, ATSPI_TEXT_GRANULARITY_WORD, "\n", 11, 12);
    assert_part(bus, peer, get, 10, ATSPI_TEXT_GRANULARITY_LINE, "z\n", 10, 12);
    assert_part(bus, peer, get, 10, ATSPI_TEXT_GRANULARITY_PARAGRAPH, "z\n", 10, 12);
    assert_part(bus, peer, get, 12, ATSPI_TEXT_GRANULARITY_PARAGRAPH, "", 12, 12);
    assert_part(bus, peer, get, G_MAXINT, ATSPI_TEXT_GRANULARITY_SENTENCE, "", 12, 12);
    assert_part(bus, peer, get, 1, 99, "", 0, 0);
    const char *at = "GetTextAtOffset";
    assert_part(bus, peer, at, 8, ATSPI_TEXT_BOUNDARY_CHAR, ".", 8, 9);
    assert_part(bus, peer, at, 7, ATSPI_TEXT_BOUNDARY_WORD_START, "x", 7, 8);
    assert_part(bus, peer, at, 7, ATSPI_TEXT_BOUNDARY_WORD_END, "x", 7, 8);
    assert_part(bus, peer, at, 11, ATSPI_TEXT_BOUNDARY_LINE_END, "z\n", 10, 12);
    assert_part(bus, peer, at, 1, 99, "", 0, 0);
    const char *before = "GetTextBeforeOffset", *after = "GetTextAfterOffset";
    assert_part(bus, peer, before, 4, ATSPI_TEXT_BOUNDARY_WORD_START, "a\xc3\xa9 ", 0, 3);
    assert_part(bus, peer, before, 0, ATSPI_TEXT_BOUNDARY_WORD_START, "", 0, 0);
    assert_part(bus, peer, before, 12, ATSPI_TEXT_BOUNDARY_CHAR, "\n", 11, 12);
    assert_part(bus, peer, after, 4, ATSPI_TEXT_BOUNDARY_WORD_START, "x", 7, 8);
    assert_part(bus, peer, after, 11, ATSPI_TEXT_BOUNDARY_WORD_START, "", 12, 12);
    assert_part(bus, peer, after, 12, ATSPI_TEXT_BOUNDARY_CHAR, "", 12, 12);

    assert_reply(bus, peer, "GetNSelections", NULL, "(1,)");
    assert_reply(bus, peer, "GetSelection", g_variant_new("(i)", 0), "(1, 3)");
    assert_reply(bus, peer, "GetSelection", g_variant_new("(i)", 1), "(0, 0)");
    assert_reply(bus, peer, "GetSelection", g_variant_new("(i)", -1), "(0, 0)");
    assert_reply(bus, peer, "GetAttributes", g_variant_new("(i)", 0), "({}, 0, 12)");
    assert_reply(bus, peer, "GetAttributeRun", g_variant_new("(ib)", 0, TRUE), "({}, 0, 12)");
    assert_reply(bus, peer, "GetDefaultAttributes", NULL, "({},)");
    assert_reply(bus, peer, "GetDefaultAttributeSet", NULL, "({},)");
    assert_reply(bus, peer, "GetAttributeValue", g_variant_new("(is)", 0, "size"), "('',)");
    assert_reply(bus, peer, "GetCharacterExtents",
        g_variant_new("(iu)", 0, ATSPI_COORD_TYPE_WINDOW), "(10, 20, 100, 30)");
    assert_reply(bus, peer, "GetCharacterExtents",
        g_variant_new("(iu)", 0, ATSPI_COORD_TYPE_PARENT), "(10, 20, 100, 30)");
    assert_reply(bus, peer, "GetCharacterExtents",
        g_variant_new("(iu)", 0, ATSPI_COORD_TYPE_SCREEN), "(-2147483648, -2147483648, 100, 30)");
    const int outside[] = { -1, 12, G_MAXINT };
    for (guint i = 0; i < G_N_ELEMENTS(outside); i++)
        assert_reply(bus, peer, "GetCharacterExtents",
            g_variant_new("(iu)", outside[i], ATSPI_COORD_TYPE_WINDOW), "(0, 0, 0, 0)");
    assert_reply(bus, peer, "GetRangeExtents",
        g_variant_new("(iiu)", 0, -1, ATSPI_COORD_TYPE_WINDOW), "(10, 20, 100, 30)");
    assert_reply(bus, peer, "GetRangeExtents",
        g_variant_new("(iiu)", 3, 3, ATSPI_COORD_TYPE_WINDOW), "(0, 0, 0, 0)");
    assert_reply(bus, peer, "GetOffsetAtPoint",
        g_variant_new("(iiu)", 11, 21, ATSPI_COORD_TYPE_WINDOW), "(-1,)");
    assert_reply(bus, peer, "GetBoundedRanges",
        g_variant_new("(iiiiuuu)", 0, 0, 9, 9, 0, 0, 0), "([],)");
    assert_reply(bus, peer, "ScrollSubstringTo", g_variant_new("(iiu)", 0, 1, 0), "(false,)");
    assert_reply(bus, peer, "ScrollSubstringToPoint",
        g_variant_new("(iiuii)", 0, 1, 0, 0, 0), "(false,)");

    guint64 editor = states_of(bus, peer, NODE(1)), kept = states_of(bus, peer, NODE(2));
    g_assert_true(has(editor, ATSPI_STATE_EDITABLE) && has(editor, ATSPI_STATE_MULTI_LINE) &&
                  has(editor, ATSPI_STATE_SELECTABLE_TEXT));
    g_assert_false(has(editor, ATSPI_STATE_READ_ONLY) || has(editor, ATSPI_STATE_SINGLE_LINE));
    g_assert_true(has(kept, ATSPI_STATE_READ_ONLY) && has(kept, ATSPI_STATE_SINGLE_LINE));
    g_assert_false(has(kept, ATSPI_STATE_EDITABLE) || has(kept, ATSPI_STATE_MULTI_LINE));
    unexport(bus, peer);
}

static void assert_error(Bus *bus, GDBusConnection *peer, const char *path,
                         const char *interface, const char *method, GVariant *args, int code) {
    Reply reply = call_bus(bus, peer, path, interface, method, args);
    g_assert_error(reply.error, G_DBUS_ERROR, code);
    g_clear_error(&reply.error);
}

// Both text interfaces are on editors alone, and answer their own methods only.
static void text_interfaces(void) {
    GDBusConnection *peer;
    Bus *bus = paired(&peer);
    publish_editors(bus);
    const char *paths[] = { NODE(1), NODE(2), NODE(3) };
    for (int i = 0; i < 3; i++) {
        g_autoptr(GVariant) names = ask(bus, peer, paths[i], ACCESSIBLE, "GetInterfaces", NULL);
        g_autofree char *listed = g_variant_print(names, FALSE);
        g_autoptr(GVariant) reply = ask(bus, peer, paths[i],
            "org.freedesktop.DBus.Introspectable", "Introspect", NULL);
        const char *introspected;
        g_variant_get(reply, "(&s)", &introspected);
        const char *wanted[] = { TEXT, EDITABLE_TEXT };
        for (int w = 0; w < 2; w++) {
            g_assert_cmpint(strstr(listed, wanted[w]) != NULL, ==, i < 2);
            g_assert_cmpint(strstr(introspected, wanted[w]) != NULL, ==, i < 2);
        }
    }
    assert_error(bus, peer, NODE(1), TEXT, "GetRole", NULL, G_DBUS_ERROR_UNKNOWN_METHOD);
    assert_error(bus, peer, NODE(1), TEXT, "SetTextContents", g_variant_new("(s)", "x"),
                 G_DBUS_ERROR_UNKNOWN_METHOD);
    assert_error(bus, peer, NODE(1), EDITABLE_TEXT, "GetAttributes", NULL,
                 G_DBUS_ERROR_UNKNOWN_METHOD);
    assert_error(bus, peer, NODE(1), EDITABLE_TEXT, "Nothing", NULL,
                 G_DBUS_ERROR_UNKNOWN_METHOD);
    assert_error(bus, peer, NODE(1), TEXT, "GetText", g_variant_new("(s)", "0"),
                 G_DBUS_ERROR_INVALID_ARGS);
    assert_error(bus, peer, NODE(1), EDITABLE_TEXT, "InsertText",
                 g_variant_new("(is)", 0, "x"), G_DBUS_ERROR_INVALID_ARGS);
    // No text on a button, and nothing on an object that is gone.
    Reply none = call_bus(bus, peer, NODE(3), TEXT, "GetText", g_variant_new("(ii)", 0, -1));
    g_assert_nonnull(none.error);
    g_clear_error(&none.error);
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    mikui_atspi_commit(bus);
    g_autoptr(GPtrArray) calls = g_ptr_array_new_with_free_func(g_free);
    taken = calls;
    Reply retired = call_bus(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents",
                             g_variant_new("(s)", "x"));
    g_assert_nonnull(retired.error);
    g_clear_error(&retired.error);
    g_assert_cmpuint(calls->len, ==, 0);
    taken = NULL;
    unexport(bus, peer);
}

// What a write call hands to the caller, or NULL where it refuses at once.
static void assert_asked(Bus *bus, GDBusConnection *peer, const char *path,
                         const char *interface, const char *method, GVariant *args,
                         const char *expected) {
    g_ptr_array_set_size(taken, 0);
    g_assert_cmpint(boolean(bus, peer, path, interface, method, args), ==, expected != NULL);
    g_assert_cmpuint(taken->len, ==, expected != NULL);
    if (expected) g_assert_cmpstr(g_ptr_array_index(taken, 0), ==, expected);
}

static void text_writes(void) {
    GDBusConnection *peer;
    Bus *bus = paired(&peer);
    publish_editors(bus);
    g_autoptr(GPtrArray) calls = g_ptr_array_new_with_free_func(g_free);
    taken = calls;
    // Kinds: 3 set, 4 insert, 5 delete, 6 select, 7 add and 8 remove a selection.
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents",
                 g_variant_new("(s)", "h\xc3\xa9"), "3 1 0 0 0 h\xc3\xa9");
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "InsertText",
                 g_variant_new("(isi)", 2, "ab", 1), "4 1 2 0 1 ab");
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "DeleteText",
                 g_variant_new("(ii)", 1, -1), "5 1 1 -1 0 ");
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "DeleteText",
                 g_variant_new("(ii)", G_MININT, G_MAXINT), "5 1 -2147483648 2147483647 0 ");
    assert_asked(bus, peer, NODE(1), TEXT, "SetCaretOffset",
                 g_variant_new("(i)", 4), "6 1 4 4 0 ");
    assert_asked(bus, peer, NODE(1), TEXT, "SetSelection",
                 g_variant_new("(iii)", 0, 5, 2), "6 1 5 2 0 ");
    assert_asked(bus, peer, NODE(1), TEXT, "SetSelection",
                 g_variant_new("(iii)", 1, 0, 1), NULL);
    assert_asked(bus, peer, NODE(1), TEXT, "SetSelection",
                 g_variant_new("(iii)", -1, 0, 1), NULL);
    // Whether there is a selection is the caller's to decide, in the order of its
    // queue: each call is handed over, with what the frame shows as its length.
    assert_asked(bus, peer, NODE(1), TEXT, "AddSelection",
                 g_variant_new("(ii)", 0, 1), "7 1 0 1 1 ");
    assert_asked(bus, peer, NODE(2), TEXT, "AddSelection",
                 g_variant_new("(ii)", 0, 1), "7 2 0 1 0 ");
    assert_asked(bus, peer, NODE(1), TEXT, "RemoveSelection",
                 g_variant_new("(i)", 0), "8 1 0 0 1 ");
    assert_asked(bus, peer, NODE(2), TEXT, "RemoveSelection",
                 g_variant_new("(i)", 0), "8 2 0 0 0 ");
    assert_asked(bus, peer, NODE(1), TEXT, "RemoveSelection", g_variant_new("(i)", 1), NULL);
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "CutText",
                 g_variant_new("(ii)", 0, 1), NULL);
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "PasteText", g_variant_new("(i)", 0), NULL);
    assert_error(bus, peer, NODE(1), EDITABLE_TEXT, "CopyText", g_variant_new("(ii)", 0, 1),
                 G_DBUS_ERROR_NOT_SUPPORTED);

    // The longest text a call may carry, and one byte more.
    g_autofree char *longest = g_strnfill(MAX_TEXT, 'x');
    g_autofree char *longer = g_strnfill(MAX_TEXT + 1, 'x');
    g_ptr_array_set_size(calls, 0);
    g_assert_true(boolean(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents",
                          g_variant_new("(s)", longest)));
    g_assert_cmpuint(calls->len, ==, 1);
    g_assert_cmpuint(strlen(g_ptr_array_index(calls, 0)), ==, strlen("3 1 0 0 0 ") + MAX_TEXT);
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents",
                 g_variant_new("(s)", longer), NULL);
    assert_asked(bus, peer, NODE(1), EDITABLE_TEXT, "InsertText",
                 g_variant_new("(isi)", 0, longer, 1), NULL);

    // What the caller refuses answers false.
    accepts = FALSE;
    g_assert_false(boolean(bus, peer, NODE(2), EDITABLE_TEXT, "SetTextContents",
                           g_variant_new("(s)", "x")));
    accepts = TRUE;

    // Writes and an action are taken in the order they came in.
    g_ptr_array_set_size(calls, 0);
    Reply replies[3] = { { 0 } };
    send_call(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents", g_variant_new("(s)", "a"),
         &replies[0]);
    send_call(bus, peer, NODE(3), ACTION, "DoAction", g_variant_new("(i)", 0), &replies[1]);
    send_call(bus, peer, NODE(1), EDITABLE_TEXT, "InsertText", g_variant_new("(isi)", 1, "b", 1),
         &replies[2]);
    while (!replies[0].done || !replies[1].done || !replies[2].done) {
        take(bus);
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(1000);
    }
    g_assert_cmpuint(calls->len, ==, 3);
    g_assert_cmpstr(g_ptr_array_index(calls, 0), ==, "3 1 0 0 0 a");
    g_assert_cmpstr(g_ptr_array_index(calls, 1), ==, "2 3 0 0 0 ");
    g_assert_cmpstr(g_ptr_array_index(calls, 2), ==, "4 1 1 0 1 b");
    for (int i = 0; i < 3; i++) {
        g_assert_no_error(replies[i].error);
        g_variant_unref(replies[i].value);
    }

    // A selection and its removal before the next frame, on an editor whose
    // frame shows none: both reach the caller, in order.
    g_ptr_array_set_size(calls, 0);
    Reply both[2] = { { 0 } };
    send_call(bus, peer, NODE(2), TEXT, "SetSelection", g_variant_new("(iii)", 0, 0, 1), &both[0]);
    send_call(bus, peer, NODE(2), TEXT, "RemoveSelection", g_variant_new("(i)", 0), &both[1]);
    while (!both[0].done || !both[1].done) {
        take(bus);
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(1000);
    }
    g_assert_cmpuint(calls->len, ==, 2);
    g_assert_cmpstr(g_ptr_array_index(calls, 0), ==, "6 2 0 1 0 ");
    g_assert_cmpstr(g_ptr_array_index(calls, 1), ==, "8 2 0 0 0 ");
    for (int i = 0; i < 2; i++) {
        g_assert_no_error(both[i].error);
        g_variant_unref(both[i].value);
    }
    taken = NULL;
    unexport(bus, peer);
}

// Run the bridge's context as a poll does, or as the close does, until
// `reply` came or `count` calls wait. Nothing takes them.
static void run_until(Bus *bus, const Reply *reply, int count) {
    for (int i = 0; i < 2000 && !(reply && reply->done) && !(count && bus->count >= count); i++) {
        while (g_main_context_iteration(bus->context, FALSE));
        while (g_main_context_iteration(NULL, FALSE));
        g_usleep(1000);
    }
}

static void assert_answer(Reply *reply, gboolean expected) {
    g_assert_true(reply->done);
    g_assert_no_error(reply->error);
    gboolean value;
    g_variant_get(reply->value, "(b)", &value);
    g_assert_cmpint(value, ==, expected);
    g_clear_pointer(&reply->value, g_variant_unref);
}

static void send_write(Bus *bus, GDBusConnection *peer, Reply *reply) {
    send_call(bus, peer, NODE(1), EDITABLE_TEXT, "SetTextContents", g_variant_new("(s)", "x"), reply);
}

static void full_queue(void) {
    GDBusConnection *peer;
    Bus *bus = paired(&peer);
    publish_editors(bus);
    bus->polling = TRUE;
    Reply replies[MAX_REQUESTS + 1] = { { 0 } };
    for (int i = 0; i <= MAX_REQUESTS; i++) send_write(bus, peer, &replies[i]);
    run_until(bus, &replies[MAX_REQUESTS], 0);
    // The one that found no room is refused; the others still wait.
    assert_answer(&replies[MAX_REQUESTS], FALSE);
    g_assert_cmpint(bus->count, ==, MAX_REQUESTS);
    g_assert_false(replies[0].done);
    for (int i = 0; i < MAX_REQUESTS; i++) mikui_atspi_answer(bus, i, TRUE);
    bus->polling = FALSE;
    for (int i = 0; i < MAX_REQUESTS; i++) {
        run_until(bus, &replies[i], 0);
        assert_answer(&replies[i], TRUE);
    }

    // Outside a poll nothing would answer a write, so it is refused.
    bus->count = 0;
    Reply late = { 0 };
    send_write(bus, peer, &late);
    run_until(bus, &late, 0);
    assert_answer(&late, FALSE);
    g_assert_cmpint(bus->count, ==, 0);
    unexport(bus, peer);
}

// A write that waits when the link goes, or when the bridge closes, is let go
// of, and the connection with it.
static void close_with_a_write(void) {
    for (int peer_first = 0; peer_first < 2; peer_first++) {
        GDBusConnection *peer;
        Bus *bus = paired(&peer);
        publish_editors(bus);
        int before = g_atomic_int_get(&finalized);
        g_object_weak_ref(G_OBJECT(bus->connection), on_finalize, NULL);
        bus->polling = TRUE;
        Reply waiting = { 0 };
        send_write(bus, peer, &waiting);
        run_until(bus, NULL, 1);
        bus->polling = FALSE;
        g_assert_cmpint(bus->count, ==, 1);
        if (peer_first) {
            g_dbus_connection_close_sync(peer, NULL, NULL);
            for (int i = 0; i < 2000 && !bus->closed; i++) {
                while (g_main_context_iteration(bus->context, FALSE));
                g_usleep(1000);
            }
            g_assert_true(bus->closed);
            g_assert_cmpint(bus->count, ==, 0);
        }
        g_clear_pointer(&bus->desktop, g_variant_unref);
        mikui_atspi_close(bus);
        for (int i = 0; i < 2000 && !waiting.done; i++) {
            while (g_main_context_iteration(NULL, FALSE));
            g_usleep(1000);
        }
        g_assert_true(waiting.done);
        g_clear_error(&waiting.error);
        g_clear_pointer(&waiting.value, g_variant_unref);
        wait_finalized(before);
        if (!peer_first) g_dbus_connection_close_sync(peer, NULL, NULL);
        g_object_unref(peer);
    }
}

static void on_text_signal(GDBusConnection *connection, const char *sender, const char *path,
                           const char *interface, const char *name, GVariant *parameters,
                           gpointer data) {
    Seen *seen = data;
    const char *detail;
    int first, second;
    g_autoptr(GVariant) value = NULL;
    g_variant_get(parameters, "(&siiv@a{sv})", &detail, &first, &second, &value, NULL);
    g_ptr_array_add(seen->seen, g_strdup_printf("%s:%s:%d:%d:%s", name, detail, first, second,
        g_variant_is_of_type(value, G_VARIANT_TYPE_STRING)
            ? g_variant_get_string(value, NULL) : ""));
}

static void publish_text(Bus *bus, uint64_t id, const MikuiAtspiText *text, uint32_t flags) {
    mikui_atspi_begin(bus);
    add(bus, (MikuiAtspiNode){ .id = 0, .role = FRAME, AT(0, 0, 200, 200) });
    add(bus, (MikuiAtspiNode){ .id = id, .role = ENTRY, .editor = text, .flags = flags });
    mikui_atspi_commit(bus);
}

static void text_events(void) {
    GDBusConnection *peer;
    Bus *bus = paired(&peer);
    Seen seen = { g_ptr_array_new_with_free_func(g_free) };
    guint object = g_dbus_connection_signal_subscribe(peer, NULL,
        ATSPI_DBUS_INTERFACE_EVENT_OBJECT, NULL, NULL, NULL, G_DBUS_SIGNAL_FLAGS_NONE,
        on_text_signal, &seen, NULL);
    MikuiAtspiText text = { .text = "abc", .caret = 3 };
    publish_text(bus, 1, &text, EDITABLE);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_ptr_array_set_size(seen.seen, 0);

    // "b" became two characters of two bytes each.
    text = (MikuiAtspiText){ .text = "a\xc3\xa9\xc3\xa9" "c", .caret = 3,
        .selection_start = 1, .selection_end = 3, .at = 1, .deleted = 1, .inserted = 2,
        .selection_moved = 1, .caret_moved = 1 };
    publish_text(bus, 1, &text, READ_ONLY);
    const char *changed[] = {
        "StateChanged:editable:0:0:", "StateChanged:read-only:1:0:",
        "TextChanged:delete:1:1:b", "TextChanged:insert:1:2:\xc3\xa9\xc3\xa9",
        "TextSelectionChanged::0:0:", "TextCaretMoved::3:0:",
    };
    assert_events(bus, &seen, changed, G_N_ELEMENTS(changed));

    // A new object says nothing of its text.
    publish_text(bus, 2, &text, READ_ONLY);
    g_dbus_connection_flush_sync(bus->connection, NULL, NULL);
    g_usleep(100000);
    while (g_main_context_iteration(NULL, FALSE));
    g_assert_cmpuint(seen.seen->len, >, 0); // the tree changed
    for (guint i = 0; i < seen.seen->len; i++)
        g_assert_false(g_str_has_prefix(g_ptr_array_index(seen.seen, i), "Text"));

    g_dbus_connection_signal_unsubscribe(peer, object);
    unexport(bus, peer);
    g_ptr_array_unref(seen.seen);
}

// Run in a fresh process with its own descriptor limit, so exhausting the table
// cannot affect the suite or the host: after the attachment has acquired its
// teardown owner, every further open fails. Any synchronous GLib call, or any
// attempt to create a descriptor or thread during close, would abort or hang it.
static void full_table(int fault) {
    if (g_test_subprocess()) {
        struct rlimit limit;
        g_assert_cmpint(getrlimit(RLIMIT_NOFILE, &limit), ==, 0);
        g_assert_cmpint(open_descriptors(), <, 128);
        limit.rlim_cur = 128;
        g_assert_cmpint(setrlimit(RLIMIT_NOFILE, &limit), ==, 0);
        stalled_close_case(TRUE, TRUE, fault);
        return;
    }
    g_test_trap_subprocess(NULL, 0, 0);
    g_test_trap_assert_passed();
}
static void full_table_close(void) { full_table(FULL_TABLE); }
static void full_table_late_close(void) { full_table(FULL_TABLE_LATE); }

int main(int argc, char **argv) {
    g_test_init(&argc, &argv, NULL);
    g_setenv("AT_SPI_BUS_ADDRESS", g_getenv("DBUS_SESSION_BUS_ADDRESS"), TRUE);
    g_test_add_func("/atspi/repeated-close", repeated_close);
    g_test_add_func("/atspi/dispatch-limits", dispatch_limits);
    g_test_add_func("/atspi/registry-assignment", registry_assignment);
    g_test_add_func("/atspi/close-after-withdrawal", close_after_withdrawal);
    g_test_add_func("/atspi/activation-before-focus", activation_before_focus);
    g_test_add_func("/atspi/first-publication", first_publication);
    g_test_add_func("/atspi/stalled-close", stalled_close);
    g_test_add_func("/atspi/stalled-registered-close", stalled_registered_close);
    g_test_add_func("/atspi/unembed-unanswered", unembed_unanswered);
    g_test_add_func("/atspi/acquire-dup-fails", acquire_dup_fails);
    g_test_add_func("/atspi/acquire-thread-fails", acquire_thread_fails);
    g_test_add_func("/atspi/attach-dup-fails", attach_dup_fails);
    g_test_add_func("/atspi/attach-thread-fails", attach_thread_fails);
    g_test_add_func("/atspi/late-close-callback", late_close_callback);
    g_test_add_func("/atspi/full-table-close", full_table_close);
    g_test_add_func("/atspi/full-table-late-close", full_table_late_close);
    g_test_add_func("/atspi/overlay-objects", overlay_objects);
    g_test_add_func("/atspi/overlay-events", overlay_events);
    g_test_add_func("/atspi/deselect-requests", deselect_requests);
    g_test_add_func("/atspi/attribute-events", attribute_events);
    g_test_add_func("/atspi/text-reads", text_reads);
    g_test_add_func("/atspi/text-interfaces", text_interfaces);
    g_test_add_func("/atspi/text-writes", text_writes);
    g_test_add_func("/atspi/text-full-queue", full_queue);
    g_test_add_func("/atspi/text-close-with-a-write", close_with_a_write);
    g_test_add_func("/atspi/text-events", text_events);
    return g_test_run();
}
