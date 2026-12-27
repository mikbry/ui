// GIO owns transport, authentication, introspection and signature validation.
// The owner dispatches the private GMainContext during poll and final close.
// Resolve paths against the current frame on every call, never cache a Node
// in GIO. The owner swaps frames and tears down outside context dispatch.
// fcntl(F_DUPFD_CLOEXEC) is POSIX.1-2008; the build compiles this as strict C11.
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#include <fcntl.h>
#include <sys/socket.h>
#include <unistd.h>
#include <gio/gio.h>
#include <atspi/atspi-constants.h>
#include <stdint.h>
#include <string.h>

#define BASE "/org/a11y/atspi/accessible"
#define ROOT ATSPI_DBUS_PATH_ROOT
#define CACHE "/org/a11y/atspi/cache"
#define ITEM "((so)(so)(so)iiassusau)"
#define REGISTRY ATSPI_DBUS_NAME_REGISTRY
#define ACCESSIBLE ATSPI_DBUS_INTERFACE_ACCESSIBLE
#define APPLICATION ATSPI_DBUS_INTERFACE_APPLICATION
#define COMPONENT ATSPI_DBUS_INTERFACE_COMPONENT
#define ACTION ATSPI_DBUS_INTERFACE_ACTION
#define SELECTION ATSPI_DBUS_INTERFACE_SELECTION
#define EQ(a,b) (strcmp((a), (b)) == 0)
#define POLL_ITERATIONS 32

#define PROP(name,type) "<property name='" name "' type='" type "' access='read'/>"
#define IN(type) "<arg type='" type "' direction='in'/>"
#define OUT(type) "<arg type='" type "' direction='out'/>"
#define METHOD(name,args) "<method name='" name "'>" args "</method>"
static const char xml[] =
    "<node><interface name='" ACCESSIBLE "'>"
    PROP("Name","s") PROP("Description","s") PROP("Parent","(so)")
    PROP("ChildCount","i") PROP("Locale","s") PROP("AccessibleId","s")
    METHOD("GetChildAtIndex", IN("i") OUT("(so)"))
    METHOD("GetChildren", OUT("a(so)"))
    METHOD("GetIndexInParent", OUT("i"))
    METHOD("GetRelationSet", OUT("a(ua(so))"))
    METHOD("GetRole", OUT("u"))
    METHOD("GetRoleName", OUT("s"))
    METHOD("GetLocalizedRoleName", OUT("s"))
    METHOD("GetState", OUT("au"))
    METHOD("GetAttributes", OUT("a{ss}"))
    METHOD("GetApplication", OUT("(so)"))
    METHOD("GetInterfaces", OUT("as"))
    "</interface><interface name='" APPLICATION "'>"
    PROP("ToolkitName","s") PROP("Version","s") PROP("ToolkitVersion","s")
    PROP("AtspiVersion","s")
    "<property name='Id' type='i' access='readwrite'/>"
    METHOD("GetLocale", IN("u") OUT("s"))
    "</interface><interface name='" COMPONENT "'>"
    METHOD("GetExtents", IN("u") OUT("(iiii)"))
    METHOD("GetPosition", IN("u") OUT("i") OUT("i"))
    METHOD("GetSize", OUT("i") OUT("i"))
    METHOD("GrabFocus", OUT("b"))
    METHOD("Contains", IN("i") IN("i") IN("u") OUT("b"))
    METHOD("GetAccessibleAtPoint", IN("i") IN("i") IN("u") OUT("(so)"))
    "</interface><interface name='" SELECTION "'>"
    PROP("NSelectedChildren","i")
    METHOD("GetSelectedChild", IN("i") OUT("(so)"))
    METHOD("SelectChild", IN("i") OUT("b"))
    METHOD("DeselectSelectedChild", IN("i") OUT("b"))
    METHOD("IsChildSelected", IN("i") OUT("b"))
    METHOD("SelectAll", OUT("b"))
    METHOD("ClearSelection", OUT("b"))
    METHOD("DeselectChild", IN("i") OUT("b"))
    "</interface><interface name='" ACTION "'>"
    PROP("NActions","i")
    METHOD("GetActions", OUT("a(sss)"))
    METHOD("GetName", IN("i") OUT("s"))
    METHOD("GetLocalizedName", IN("i") OUT("s"))
    METHOD("GetDescription", IN("i") OUT("s"))
    METHOD("GetKeyBinding", IN("i") OUT("s"))
    METHOD("DoAction", IN("i") OUT("b"))
    "</interface><interface name='" ATSPI_DBUS_INTERFACE_CACHE "'>"
    METHOD("GetItems", OUT("a" ITEM))
    "</interface></node>";

// Order matches the Rust Role enum. The names are those of libatspi.
static const struct { guint role; const char *name; } roles[] = {
    { ATSPI_ROLE_FRAME, "frame" },
    { ATSPI_ROLE_PANEL, "panel" },
    { ATSPI_ROLE_LABEL, "label" },
    { ATSPI_ROLE_PUSH_BUTTON, "push button" },
    { ATSPI_ROLE_PROGRESS_BAR, "progress bar" },
    { ATSPI_ROLE_MENU, "menu" },
    { ATSPI_ROLE_MENU_BAR, "menu bar" },
    { ATSPI_ROLE_MENU_ITEM, "menu item" },
    { ATSPI_ROLE_CHECK_MENU_ITEM, "check menu item" },
    { ATSPI_ROLE_RADIO_MENU_ITEM, "radio menu item" },
    { ATSPI_ROLE_LIST_BOX, "list box" },
    { ATSPI_ROLE_LIST_ITEM, "list item" },
    { ATSPI_ROLE_COMBO_BOX, "combo box" },
    { ATSPI_ROLE_DIALOG, "dialog" },
    { ATSPI_ROLE_ALERT, "alert" },
    { ATSPI_ROLE_TOOL_TIP, "tool tip" },
    { ATSPI_ROLE_LINK, "link" },
    { ATSPI_ROLE_LANDMARK, "landmark" },
    { ATSPI_ROLE_NOTIFICATION, "notification" },
    { ATSPI_ROLE_STATUS_BAR, "status bar" },
    { ATSPI_ROLE_HEADING, "heading" },
    { ATSPI_ROLE_IMAGE, "image" },
    { ATSPI_ROLE_ENTRY, "entry" },
    { ATSPI_ROLE_PASSWORD_TEXT, "password text" },
};

// What bridge.rs sets in MikuiAtspiNode.states, in its order.
enum {
    IS_DISABLED = 1u << 0, IS_FOCUSABLE = 1u << 1, HAS_PRESS = 1u << 2,
    IS_FOCUSED = 1u << 3, IS_LIVE = 1u << 4, IS_ACTIVE = 1u << 5,
};

// The bits of MikuiAtspiNode.flags, in the order of the Rust module `flag`.
enum {
    EXPANDABLE = 1u << 0, EXPANDED = 1u << 1, HAS_POPUP = 1u << 2,
    CHECKABLE = 1u << 3, CHECKED = 1u << 4, SELECTABLE = 1u << 5,
    SELECTED = 1u << 6, MODAL = 1u << 7, MULTISELECTABLE = 1u << 8,
    LIST = 1u << 9, SELECTION_CHANGED = 1u << 10,
};

// The flags that are states, with the detail of their change event.
static const struct { uint32_t flag; guint state; const char *detail; } states[] = {
    { EXPANDABLE, ATSPI_STATE_EXPANDABLE, "expandable" },
    { EXPANDED, ATSPI_STATE_EXPANDED, "expanded" },
    { HAS_POPUP, ATSPI_STATE_HAS_POPUP, "has-popup" },
    { CHECKABLE, ATSPI_STATE_CHECKABLE, "checkable" },
    { CHECKED, ATSPI_STATE_CHECKED, "checked" },
    { SELECTABLE, ATSPI_STATE_SELECTABLE, "selectable" },
    { SELECTED, ATSPI_STATE_SELECTED, "selected" },
    { MODAL, ATSPI_STATE_MODAL, "modal" },
    { MULTISELECTABLE, ATSPI_STATE_MULTISELECTABLE, "multiselectable" },
};

// What SelectChild and the deselecting methods do with a child, decided by the
// caller. MikuiAtspiNode.choose holds both: SelectChild's under CHOOSE_MASK and
// the deselecting methods' DESELECT_SHIFT higher.
enum { CHOOSE_REFUSE, CHOOSE_NOTHING, CHOOSE_PRESS };
enum { CHOOSE_MASK = 3, DESELECT_SHIFT = 2 };

// One object of a frame as the caller hands it over. Everything it points to is
// copied before mikui_atspi_add returns. An ID of 0, the frame's, is no
// relation.
typedef struct {
    uint64_t id, parent, controls, labelled_by;
    const char *name, *description, *value; // value is NULL where there is none
    const uint64_t *described_by;
    uint32_t described_len, role, flags, level, rank, announce, choose, states;
    int32_t bounds[4];
} MikuiAtspiNode;
_Static_assert(sizeof(MikuiAtspiNode) ==
               4 * sizeof(uint64_t) + 4 * sizeof(void *) + 12 * 4,
               "MikuiAtspiNode differs from RawNode in bridge.rs");

typedef struct Node {
    uint64_t id, controls, labelled_by, *described_by;
    char *path, *name, *description, *value;
    struct Node *parent;
    GPtrArray *children;
    int index, bounds[4];
    guint role;
    uint32_t described_len, flags, level, rank, announce, choose;
    gboolean disabled, focusable, press, focused, live, active;
} Node;

typedef struct {
    GMainContext *context;
    GDBusConnection *connection;
    GDBusProxy *registry;
    GDBusNodeInfo *info;
    guint registration, cache_registration;
    GVariant *desktop;
    char *title;
    int app_id;
    GHashTable *frame, *next;
    GPtrArray *order, *next_order;
    gboolean accept, closing, closed;
    // Window activation last announced to clients. Tree withdrawal and retry
    // never change it; only a frame with a different state or close does.
    gboolean announced_active;
    // Path of the frame that announced it, kept while the tree is withdrawn so
    // close can still deactivate it.
    char *active_path;
    int request;
    uint64_t target;
    // Asynchronous teardown operations whose callbacks have not run yet.
    int pending;
    // Teardown owner, acquired before the attachment is exposed (see below).
    GMutex td_lock;
    GCond td_cond;
    int td_cmd;
    int td_fd;
    gint64 td_end;
    GThread *td_thread;
    gboolean td_ready;
#ifdef MIKUI_ATSPI_TESTING
    // Per-bridge test seams and observations, compiled out of production.
    int (*dup_fd)(int);
    GThread *(*spawn)(GThreadFunc, gpointer);
    gint64 hard_us, close_delay_us;
    int *unembeds; // test-owned counter, valid after the bridge is freed
#endif
} Bus;

static void free_node(gpointer data) {
    Node *node = data;
    g_free(node->path);
    g_free(node->name);
    g_free(node->description);
    g_free(node->value);
    g_free(node->described_by);
    g_ptr_array_unref(node->children);
    g_free(node);
}

void mikui_atspi_begin(Bus *bus) {
    bus->next = g_hash_table_new_full(g_str_hash, g_str_equal, NULL, free_node);
    bus->next_order = g_ptr_array_new();
    Node *root = g_new0(Node, 1);
    root->path = g_strdup(ROOT);
    root->role = ATSPI_ROLE_APPLICATION;
    root->name = g_strdup(bus->title);
    root->description = g_strdup("");
    root->children = g_ptr_array_new();
    root->index = -1;
    g_ptr_array_add(bus->next_order, root);
    g_hash_table_insert(bus->next, root->path, root);
}

static char *path_for(uint64_t id) {
    return g_strdup_printf(BASE "/n%" G_GUINT64_FORMAT, (guint64)id);
}

void mikui_atspi_add(Bus *bus, const MikuiAtspiNode *given) {
    g_autofree char *parent_path = given->id ? path_for(given->parent) : g_strdup(ROOT);
    Node *ancestor = g_hash_table_lookup(bus->next, parent_path);
    g_assert(ancestor && given->role < G_N_ELEMENTS(roles));
    Node *node = g_new0(Node, 1);
    node->path = path_for(given->id);
    node->id = given->id;
    node->name = g_strdup(given->name);
    node->description = g_strdup(given->description);
    node->value = g_strdup(given->value);
    node->role = roles[given->role].role;
    node->parent = ancestor;
    node->children = g_ptr_array_new();
    node->index = ancestor->children->len;
    g_ptr_array_add(ancestor->children, node);
    memcpy(node->bounds, given->bounds, sizeof node->bounds);
    node->controls = given->controls;
    node->labelled_by = given->labelled_by;
    node->described_len = given->described_len;
    if (node->described_len) {
        node->described_by = g_new(uint64_t, node->described_len);
        memcpy(node->described_by, given->described_by,
               node->described_len * sizeof *node->described_by);
    }
    node->flags = given->flags;
    node->level = given->level;
    node->rank = given->rank;
    node->announce = given->announce;
    node->choose = given->choose;
    node->disabled = (given->states & IS_DISABLED) != 0;
    node->focusable = (given->states & IS_FOCUSABLE) != 0;
    node->press = (given->states & HAS_PRESS) != 0;
    node->focused = (given->states & IS_FOCUSED) != 0;
    node->live = (given->states & IS_LIVE) != 0;
    node->active = (given->states & IS_ACTIVE) != 0;
    g_ptr_array_add(bus->next_order, node);
    g_hash_table_insert(bus->next, node->path, node);
}

static const char *unique(Bus *bus) {
    // A message-bus connection always has a name; a bare peer link does not.
    const char *name = g_dbus_connection_get_unique_name(bus->connection);
    return name ? name : "";
}

static GVariant *reference(Bus *bus, Node *node) {
    return g_variant_new("(so)", node ? unique(bus) : "", node ? node->path : ATSPI_DBUS_PATH_NULL);
}

static void event(Bus *bus, Node *node, const char *signal, const char *detail,
                  int index, GVariant *value) {
    g_dbus_connection_emit_signal(bus->connection, NULL, node->path,
        ATSPI_DBUS_INTERFACE_EVENT_OBJECT, signal,
        g_variant_new("(siiva{sv})", detail, index, 0, value, NULL), NULL);
}

// libatspi refreshes its cached state from the state-changed signal, so the
// `active` change precedes the window event for a client holding the frame.
static void set_active(Bus *bus, const char *path, gboolean active) {
    g_dbus_connection_emit_signal(bus->connection, NULL, path,
        ATSPI_DBUS_INTERFACE_EVENT_OBJECT, "StateChanged",
        g_variant_new("(siiva{sv})", "active", active, 0, g_variant_new_int32(0), NULL), NULL);
    g_dbus_connection_emit_signal(bus->connection, NULL, path,
        "org.a11y.atspi.Event.Window", active ? "Activate" : "Deactivate",
        g_variant_new("(siiva{sv})", "", 0, 0, g_variant_new_int32(0), NULL), NULL);
    bus->announced_active = active;
    g_free(bus->active_path);
    bus->active_path = active ? g_strdup(path) : NULL;
}

static Node *frame_of(GPtrArray *order) {
    for (guint i = 0; order && i < order->len; i++) {
        Node *node = g_ptr_array_index(order, i);
        if (node->role == ATSPI_ROLE_FRAME) return node;
    }
    return NULL;
}

static GVariant *state(Node *node);

// What has the focus can take it, with or without a route to focus it again.
static gboolean focusable(const Node *node) {
    return node->focusable || node->focused;
}

static GVariant *interface_names(Node *node) {
    const char *names[5];
    int count = 0;
    names[count++] = ACCESSIBLE;
    names[count++] = node->parent ? COMPONENT : APPLICATION;
    if (node->press) names[count++] = ACTION;
    if (node->flags & LIST) names[count++] = SELECTION;
    names[count] = NULL;
    return g_variant_new_strv(names, -1);
}

static GVariant *cache_item(Bus *bus, Node *node) {
    return g_variant_new("(@(so)(so)@(so)ii@assus@au)", reference(bus, node), unique(bus), ROOT,
        node->parent ? reference(bus, node->parent) : bus->desktop, node->index,
        (int)node->children->len, interface_names(node), node->name, node->role,
        node->description, state(node));
}

static void changes(Bus *bus, GPtrArray *order, GHashTable *to, gboolean adding) {
    // Remove children before parents, add parents before children.
    for (guint i = 0; i < order->len; i++) {
        Node *node = g_ptr_array_index(order, adding ? i : order->len - i - 1);
        Node *other = g_hash_table_lookup(to, node->path);
        if (!other)
            g_dbus_connection_emit_signal(bus->connection, NULL, CACHE, ATSPI_DBUS_INTERFACE_CACHE,
                adding ? "AddAccessible" : "RemoveAccessible",
                adding ? g_variant_new("(@" ITEM ")", cache_item(bus, node))
                       : g_variant_new("(@(so))", reference(bus, node)), NULL);
        if (node->parent && (!other || node->index != other->index ||
                             !EQ(node->parent->path, other->parent->path))) {
            if (g_hash_table_contains(to, node->parent->path))
                event(bus, node->parent, "ChildrenChanged", adding ? "add" : "remove",
                      node->index, reference(bus, node));
        }
        // Focus loss goes out with the removals. Gains wait until the new tree
        // and the window activation have been announced (see focus_gains).
        if (!adding && node->focused && (!other || !other->focused))
            event(bus, node, "StateChanged", "focused", 0, g_variant_new_int32(0));
        if (!adding || !other)
            continue;
        if (node->disabled != other->disabled) {
            event(bus, node, "StateChanged", "enabled", !node->disabled, g_variant_new_int32(0));
            event(bus, node, "StateChanged", "sensitive", !node->disabled, g_variant_new_int32(0));
        }
        for (guint s = 0; s < G_N_ELEMENTS(states); s++) {
            gboolean set = (node->flags & states[s].flag) != 0;
            if (set != ((other->flags & states[s].flag) != 0))
                event(bus, node, "StateChanged", states[s].detail, set, g_variant_new_int32(0));
        }
        if (focusable(node) != focusable(other))
            event(bus, node, "StateChanged", "focusable", focusable(node), g_variant_new_int32(0));
        // The attributes that change on an object that stays. The event cannot
        // say that one is gone, so a gone one is told as an empty string.
        if (g_strcmp0(node->value, other->value))
            event(bus, node, "AttributesChanged", "valuetext", 0,
                  g_variant_new_string(node->value ? node->value : ""));
        if (node->level != other->level) {
            char level[12] = "";
            if (node->level) g_snprintf(level, sizeof level, "%u", node->level);
            event(bus, node, "AttributesChanged", "level", 0, g_variant_new_string(level));
        }
        if (node->role != other->role)
            event(bus, node, "PropertyChange", "accessible-role", 0,
                  g_variant_new_uint32(node->role));
        if (!EQ(node->description, other->description))
            event(bus, node, "PropertyChange", "accessible-description", 0,
                  g_variant_new_string(node->description));
        if (!EQ(node->name, other->name)) {
            event(bus, node, "PropertyChange", "accessible-name", 0, g_variant_new_string(node->name));
            if (node->live)
                event(bus, node, "Announcement", "", 1, g_variant_new_string(node->name));
        }
        if (memcmp(node->bounds, other->bounds, sizeof node->bounds) != 0)
            event(bus, node, "BoundsChanged", "", 0, g_variant_new("(iiii)",
                node->bounds[0], node->bounds[1], node->bounds[2], node->bounds[3]));
    }
}

// What a presented frame says beside its states: a changed choice, and a live
// region that appeared or has a new text. The caller decides which.
static void notices(Bus *bus, GPtrArray *order) {
    for (guint i = 0; i < order->len; i++) {
        Node *node = g_ptr_array_index(order, i);
        if (node->flags & SELECTION_CHANGED)
            event(bus, node, "SelectionChanged", "", 0, g_variant_new_int32(0));
        if (node->announce)
            event(bus, node, "Announcement", "", node->announce,
                  g_variant_new_string(node->name));
    }
}

// Announce focus last: a client must know the tree and the active window
// before it hears which control gained focus.
static void focus_gains(Bus *bus, GPtrArray *order, GHashTable *old) {
    for (guint i = 0; i < order->len; i++) {
        Node *node = g_ptr_array_index(order, i);
        Node *other = g_hash_table_lookup(old, node->path);
        if (node->focused && (!other || !other->focused))
            event(bus, node, "StateChanged", "focused", 1, g_variant_new_int32(0));
    }
}

void mikui_atspi_commit(Bus *bus) {
    GHashTable *old = bus->frame;
    GPtrArray *old_order = bus->order;
    bus->order = g_steal_pointer(&bus->next_order);
    bus->frame = g_steal_pointer(&bus->next);
    Node *frame = frame_of(bus->order);
    if (!old) {
        // Initial state travels in the cache; there is no earlier state to change.
        if (frame && frame->active) {
            bus->announced_active = TRUE;
            bus->active_path = g_strdup(frame->path);
        }
    } else {
        // A withdrawn tree has no frame and leaves the announced state alone, so
        // a presentation retry never re-activates a window that kept focus.
        changes(bus, old_order, bus->frame, FALSE);
        changes(bus, bus->order, old, TRUE);
        notices(bus, bus->order);
        if (frame && frame->active != bus->announced_active)
            set_active(bus, frame->path, frame->active);
        focus_gains(bus, bus->order, old);
        g_ptr_array_unref(old_order);
        g_hash_table_unref(old);
    }
}

static Node *next_selected(Node *node, int *index) {
    for (guint i = 0; i < node->children->len; i++) {
        Node *child = g_ptr_array_index(node->children, i);
        if ((child->flags & SELECTED) && !(*index)--) return child;
        Node *below = next_selected(child, index);
        if (below) return below;
    }
    return NULL;
}

// The index-th selected element of a list, which a group may hold, or NULL.
static Node *selected_child(Node *node, int index) {
    return index < 0 ? NULL : next_selected(node, &index);
}

static GVariant *property(GDBusConnection *connection, const char *sender, const char *path,
                          const char *interface, const char *key, GError **error, gpointer data) {
    Bus *bus = data;
    Node *node = g_hash_table_lookup(bus->frame, path);
    if (!node) {
        g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_UNKNOWN_OBJECT, "Retired object");
        return NULL;
    }
    if (EQ(key, "Name")) return g_variant_new_string(node->name);
    if (EQ(key, "Description")) return g_variant_new_string(node->description);
    if (EQ(key, "AccessibleId")) return g_variant_new_string(path);
    if (EQ(key, "Parent")) return node->parent ? reference(bus, node->parent) : g_variant_ref(bus->desktop);
    if (EQ(key, "ChildCount")) return g_variant_new_int32(node->children->len);
    if (EQ(key, "NActions")) return g_variant_new_int32(node->press);
    if (EQ(key, "NSelectedChildren")) {
        int count = 0;
        while (selected_child(node, count)) count++;
        return g_variant_new_int32(count);
    }
    if (EQ(key, "Id")) return g_variant_new_int32(bus->app_id);
    if (EQ(key, "ToolkitName")) return g_variant_new_string("mikui");
    if (EQ(key, "AtspiVersion")) return g_variant_new_string("2.1");
    return g_variant_new_string("");
}

static gboolean set_property(GDBusConnection *connection, const char *sender, const char *path,
                             const char *interface, const char *key, GVariant *value,
                             GError **error, gpointer data) {
    Bus *bus = data;
    // GIO tracks NameOwnerChanged on this same context, including activation
    // by Embed. The desktop reference is not proof of the sender's identity.
    g_autofree char *owner = bus->registry ? g_dbus_proxy_get_name_owner(bus->registry) : NULL;
    if (bus->closing || bus->closed || connection != bus->connection || !owner || !sender ||
        !g_dbus_is_unique_name(sender) || !EQ(sender, owner) ||
        g_strcmp0(path, ROOT) || g_strcmp0(interface, APPLICATION) || g_strcmp0(key, "Id") ||
        !value || !g_variant_is_of_type(value, G_VARIANT_TYPE_INT32)) {
        g_set_error_literal(error, G_DBUS_ERROR, G_DBUS_ERROR_ACCESS_DENIED,
                            "Only the registry may assign Application.Id");
        return FALSE;
    }
    bus->app_id = g_variant_get_int32(value);
    return TRUE;
}

static const char *role_name(guint role) {
    if (role == ATSPI_ROLE_APPLICATION) return "application";
    for (guint i = 0; i < G_N_ELEMENTS(roles); i++)
        if (roles[i].role == role) return roles[i].name;
    return "panel";
}

static GVariant *state(Node *node) {
    guint64 bits = (G_GUINT64_CONSTANT(1) << ATSPI_STATE_VISIBLE) |
                   (G_GUINT64_CONSTANT(1) << ATSPI_STATE_SHOWING);
    if (!node->disabled)
        bits |= (1u << ATSPI_STATE_ENABLED) | (1u << ATSPI_STATE_SENSITIVE);
    if (focusable(node)) bits |= 1u << ATSPI_STATE_FOCUSABLE;
    // A highlighted row is focused while its component keeps the keyboard.
    if (node->focused) bits |= 1u << ATSPI_STATE_FOCUSED;
    for (guint i = 0; i < G_N_ELEMENTS(states); i++)
        if (node->flags & states[i].flag) bits |= G_GUINT64_CONSTANT(1) << states[i].state;
    if (node->active) bits |= 1u << ATSPI_STATE_ACTIVE;
    guint32 words[] = { (guint32)bits, (guint32)(bits >> 32) };
    return g_variant_new_fixed_array(G_VARIANT_TYPE_UINT32, words, 2, 4);
}

static GVariant *request(Bus *bus, Node *node, int action, gboolean supported) {
    gboolean accepted = supported && !bus->closing && bus->accept && !bus->request;
    if (accepted) {
        bus->target = node->id;
        bus->request = action;
    }
    return g_variant_new("(b)", accepted);
}

// The object with this ID in the published frame, or NULL: a relation may name
// an object that is not there.
static Node *find(Bus *bus, uint64_t id) {
    if (!id) return NULL;
    g_autofree char *path = path_for(id);
    return g_hash_table_lookup(bus->frame, path);
}

static gboolean describes(Node *node, uint64_t id) {
    for (uint32_t i = 0; i < node->described_len; i++)
        if (node->described_by[i] == id) return TRUE;
    return FALSE;
}

static void relation(Bus *bus, GVariantBuilder *set, guint type, GPtrArray *targets) {
    if (targets->len) {
        GVariantBuilder objects;
        g_variant_builder_init(&objects, G_VARIANT_TYPE("a(so)"));
        for (guint i = 0; i < targets->len; i++)
            g_variant_builder_add_value(&objects, reference(bus, g_ptr_array_index(targets, i)));
        g_variant_builder_add(set, "(ua(so))", type, &objects);
    }
    g_ptr_array_set_size(targets, 0);
}

// Both directions of each relation, from the frame as it is at the call.
static GVariant *relations(Bus *bus, Node *node) {
    GVariantBuilder set;
    g_variant_builder_init(&set, G_VARIANT_TYPE("a(ua(so))"));
    g_autoptr(GPtrArray) targets = g_ptr_array_new();
    Node *other = find(bus, node->controls);
    if (other) g_ptr_array_add(targets, other);
    relation(bus, &set, ATSPI_RELATION_CONTROLLER_FOR, targets);
    for (guint i = 0; node->id && i < bus->order->len; i++) {
        other = g_ptr_array_index(bus->order, i);
        if (other->controls == node->id) g_ptr_array_add(targets, other);
    }
    relation(bus, &set, ATSPI_RELATION_CONTROLLED_BY, targets);
    for (uint32_t i = 0; i < node->described_len; i++) {
        other = find(bus, node->described_by[i]);
        if (other) g_ptr_array_add(targets, other);
    }
    relation(bus, &set, ATSPI_RELATION_DESCRIBED_BY, targets);
    for (guint i = 0; node->id && i < bus->order->len; i++) {
        other = g_ptr_array_index(bus->order, i);
        if (describes(other, node->id)) g_ptr_array_add(targets, other);
    }
    relation(bus, &set, ATSPI_RELATION_DESCRIPTION_FOR, targets);
    other = find(bus, node->labelled_by);
    if (other) g_ptr_array_add(targets, other);
    relation(bus, &set, ATSPI_RELATION_LABELLED_BY, targets);
    return g_variant_new("(a(ua(so)))", &set);
}

static GVariant *attributes(Node *node) {
    GVariantBuilder map;
    g_variant_builder_init(&map, G_VARIANT_TYPE("a{ss}"));
    if (node->value) g_variant_builder_add(&map, "{ss}", "valuetext", node->value);
    if (node->level) {
        char level[12];
        g_snprintf(level, sizeof level, "%u", node->level);
        g_variant_builder_add(&map, "{ss}", "level", level);
    }
    // The only landmark here is that of a Navigation Menu.
    if (node->role == ATSPI_ROLE_LANDMARK)
        g_variant_builder_add(&map, "{ss}", "xml-roles", "navigation");
    return g_variant_new("(a{ss})", &map);
}

// The point of a call in window coordinates. There is no screen origin here.
static gboolean window_point(Node *node, GVariant *params, gint64 *x, gint64 *y) {
    gint32 given_x, given_y;
    guint coords;
    g_variant_get(params, "(iiu)", &given_x, &given_y, &coords);
    *x = given_x;
    *y = given_y;
    if (coords == ATSPI_COORD_TYPE_PARENT && node->parent) {
        *x += node->parent->bounds[0];
        *y += node->parent->bounds[1];
        return TRUE;
    }
    return coords == ATSPI_COORD_TYPE_WINDOW;
}

static gboolean holds(Node *node, gint64 x, gint64 y) {
    return x >= node->bounds[0] && x < (gint64)node->bounds[0] + node->bounds[2] &&
           y >= node->bounds[1] && y < (gint64)node->bounds[1] + node->bounds[3];
}

// The topmost painted of `node` and what it holds: a popup may lie outside its
// parent. Of equal rank the later one in preorder is on top.
static void topmost(Node *node, gint64 x, gint64 y, Node **found) {
    if (holds(node, x, y) && (!*found || node->rank >= (*found)->rank)) *found = node;
    for (guint i = 0; i < node->children->len; i++)
        topmost(g_ptr_array_index(node->children, i), x, y, found);
}

static Node *child_at(Node *node, int index) {
    return (guint)index < node->children->len ? g_ptr_array_index(node->children, index) : NULL;
}

// Answer with what the caller decided for this child.
static GVariant *decided(Bus *bus, Node *child, uint32_t choose) {
    if (choose == CHOOSE_PRESS) return request(bus, child, 2, child->press);
    return g_variant_new("(b)", choose == CHOOSE_NOTHING);
}

// SelectChild and the other methods of the Selection interface.
static GVariant *selection(Bus *bus, Node *node, const char *method, GVariant *params) {
    // Nothing here makes or takes back all choices at once.
    if (EQ(method, "SelectAll") || EQ(method, "ClearSelection"))
        return g_variant_new("(b)", FALSE);
    int index;
    g_variant_get(params, "(i)", &index);
    if (EQ(method, "GetSelectedChild"))
        return g_variant_new("(@(so))", reference(bus, selected_child(node, index)));
    Node *child = child_at(node, index);
    if (EQ(method, "IsChildSelected"))
        return g_variant_new("(b)", child && (child->flags & SELECTED));
    if (EQ(method, "SelectChild") && child)
        return decided(bus, child, child->choose & CHOOSE_MASK);
    // DeselectSelectedChild counts among the selected children only.
    if (EQ(method, "DeselectSelectedChild")) child = selected_child(node, index);
    else if (!EQ(method, "DeselectChild")) child = NULL;
    if (child) return decided(bus, child, (child->choose >> DESELECT_SHIFT) & CHOOSE_MASK);
    return g_variant_new("(b)", FALSE);
}

static GVariant *call(Bus *bus, Node *node, const char *interface, const char *method,
                      GVariant *params) {
    if (EQ(interface, SELECTION)) return selection(bus, node, method, params);
    if (EQ(method, "GetRole")) return g_variant_new("(u)", node->role);
    if (EQ(method, "GetRoleName") || EQ(method, "GetLocalizedRoleName"))
        return g_variant_new("(s)", role_name(node->role));
    if (EQ(method, "GetState")) return g_variant_new("(@au)", state(node));
    if (EQ(method, "GetIndexInParent")) return g_variant_new("(i)", node->index);
    if (EQ(method, "GetApplication")) return g_variant_new("((so))", unique(bus), ROOT);
    if (EQ(method, "GetAttributes")) return attributes(node);
    if (EQ(method, "GetRelationSet")) return relations(bus, node);
    if (EQ(method, "GetLocale")) return g_variant_new("(s)", "");
    if (EQ(method, "GetInterfaces")) return g_variant_new("(@as)", interface_names(node));
    if (EQ(method, "GetChildren")) {
        GVariantBuilder children;
        g_variant_builder_init(&children, G_VARIANT_TYPE("a(so)"));
        for (guint i = 0; i < node->children->len; i++)
            g_variant_builder_add_value(&children, reference(bus, g_ptr_array_index(node->children, i)));
        return g_variant_new("(a(so))", &children);
    }
    if (EQ(method, "GetChildAtIndex")) {
        int i;
        g_variant_get(params, "(i)", &i);
        return g_variant_new("(@(so))", reference(bus, child_at(node, i)));
    }
    if (EQ(method, "Contains") || EQ(method, "GetAccessibleAtPoint")) {
        gint64 x, y;
        gboolean known = window_point(node, params, &x, &y);
        if (EQ(method, "Contains")) return g_variant_new("(b)", known && holds(node, x, y));
        Node *found = NULL;
        if (known) topmost(node, x, y, &found);
        return g_variant_new("(@(so))", reference(bus, found));
    }
    if (EQ(method, "GrabFocus")) return request(bus, node, 1, node->focusable);
    if (EQ(method, "GetSize")) return g_variant_new("(ii)", node->bounds[2], node->bounds[3]);
    if (EQ(method, "GetExtents") || EQ(method, "GetPosition")) {
        guint coords;
        g_variant_get(params, "(u)", &coords);
        int x = node->bounds[0], y = node->bounds[1];
        if (coords == ATSPI_COORD_TYPE_PARENT && node->parent) {
            x -= node->parent->bounds[0];
            y -= node->parent->bounds[1];
        } else if (coords != ATSPI_COORD_TYPE_WINDOW) {
            // No reliable global origin on Wayland. Never return local x/y as screen pixels.
            x = y = G_MININT;
        }
        if (EQ(method, "GetPosition")) return g_variant_new("(ii)", x, y);
        return g_variant_new("((iiii))", x, y, node->bounds[2], node->bounds[3]);
    }
    if (EQ(method, "GetActions")) {
        GVariantBuilder actions;
        g_variant_builder_init(&actions, G_VARIANT_TYPE("a(sss)"));
        g_variant_builder_add(&actions, "(sss)", "press", "Press", "");
        return g_variant_new("(a(sss))", &actions);
    }
    // Remaining Action methods all take a signed index.
    int i;
    g_variant_get(params, "(i)", &i);
    if (EQ(method, "DoAction")) return request(bus, node, 2, node->press && i == 0);
    if (i || EQ(method, "GetKeyBinding")) return g_variant_new("(s)", "");
    return g_variant_new("(s)", EQ(method, "GetDescription") ? "Press" : "press");
}

static void method_call(GDBusConnection *connection, const char *sender, const char *path,
                        const char *interface, const char *method, GVariant *params,
                        GDBusMethodInvocation *invocation, gpointer data) {
    Bus *bus = data;
    Node *node = g_hash_table_lookup(bus->frame, path);
    if (EQ(path, CACHE)) {
        GVariantBuilder items;
        g_variant_builder_init(&items, G_VARIANT_TYPE("a" ITEM));
        for (guint i = 0; i < bus->order->len; i++)
            g_variant_builder_add_value(&items, cache_item(bus, g_ptr_array_index(bus->order, i)));
        g_dbus_method_invocation_return_value(invocation, g_variant_new("(a" ITEM ")", &items));
        return;
    }
    if (!node || (EQ(interface, ACTION) && !node->press) ||
        (EQ(interface, SELECTION) && !(node->flags & LIST))) {
        g_dbus_method_invocation_return_error_literal(invocation, G_DBUS_ERROR,
            G_DBUS_ERROR_UNKNOWN_OBJECT, "Retired object");
        return;
    }
    g_dbus_method_invocation_return_value(invocation,
        call(bus, node, interface, method, params));
}

static char **enumerate(GDBusConnection *connection, const char *sender, const char *path,
                        gpointer data) {
    Bus *bus = data;
    char **names = g_new0(char *, g_hash_table_size(bus->frame) + 1);
    GHashTableIter iter;
    gpointer key;
    guint i = 0;
    g_hash_table_iter_init(&iter, bus->frame);
    while (g_hash_table_iter_next(&iter, &key, NULL))
        names[i++] = g_path_get_basename(key);
    return names;
}

static GDBusInterfaceInfo **introspect(GDBusConnection *connection, const char *sender,
                                       const char *path, const char *name, gpointer data) {
    Bus *bus = data;
    if (!name) return g_new0(GDBusInterfaceInfo *, 1);
    g_autofree char *full = g_strconcat(BASE "/", name, NULL);
    Node *node = g_hash_table_lookup(bus->frame, full);
    if (!node) return NULL;
    // The same interfaces as GetInterfaces and the cache item name.
    g_autoptr(GVariant) names = g_variant_ref_sink(interface_names(node));
    GDBusInterfaceInfo **interfaces =
        g_new0(GDBusInterfaceInfo *, g_variant_n_children(names) + 1);
    for (gsize i = 0; i < g_variant_n_children(names); i++) {
        const char *interface;
        g_variant_get_child(names, i, "&s", &interface);
        interfaces[i] = g_dbus_interface_info_ref(
            g_dbus_node_info_lookup_interface(bus->info, interface));
    }
    return interfaces;
}

static const GDBusInterfaceVTable *dispatch(GDBusConnection *connection, const char *sender,
        const char *path, const char *interface, const char *name, gpointer *out, gpointer data) {
    static const GDBusInterfaceVTable vtable = {
        .method_call = method_call, .get_property = property, .set_property = set_property
    };
    *out = data;
    return &vtable;
}

static void connection_closed(GDBusConnection *connection, gboolean vanished,
                              GError *error, gpointer data) {
    Bus *bus = data;
    bus->closed = TRUE;
    bus->accept = FALSE;
    bus->request = 0;
}

static void own_connection(Bus *bus, GDBusConnection *connection) {
    bus->connection = connection;
    // Install before the first poll: the peer may initiate shutdown.
    g_signal_connect(connection, "closed", G_CALLBACK(connection_closed), bus);
}

static void dispatch_pending(Bus *bus) {
    // One iteration can dispatch every ready source of the highest priority.
    // request() enforces the single action slot even within that iteration.
    for (int i = 0; i < POLL_ITERATIONS && !bus->request; i++)
        if (!g_main_context_iteration(bus->context, FALSE)) break;
}

int mikui_atspi_poll(Bus *bus, int accept, uint64_t *id) {
    bus->accept = accept && !bus->closed;
    bus->request = 0;
    dispatch_pending(bus);
    bus->accept = FALSE;
    *id = bus->target;
    return bus->request;
}

static GVariant *socket_call(Bus *bus, const char *method, const GVariantType *reply) {
    return g_dbus_connection_call_sync(bus->connection, REGISTRY, ROOT,
        ATSPI_DBUS_INTERFACE_SOCKET, method, g_variant_new("((so))", unique(bus), ROOT),
        reply, G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
}

// Teardown runs on the bridge's private context and makes no synchronous GIO
// call: those create a fresh main context (an eventfd or pipe) per call, and
// GLib aborts when that cannot be allocated, which is exactly when descriptors
// are scarce. Delivery, Unembed and close are asynchronous operations whose
// callbacks run on the private context and only decrement `pending`.
//
// Everything teardown needs is acquired before the attachment is exposed, while
// resources exist: a duplicate of the socket descriptor and one parked thread.
// If either cannot be acquired, attaching fails cleanly. Close therefore never
// has to create a descriptor or a thread. The thread bounds the transport waits
// (500 ms after close begins it shuts the socket down through its own
// descriptor, so GIO closing its descriptor cannot race it, and pending
// operations complete with an error) and, if the owner's hard deadline passes
// with completions outstanding, takes the whole bridge over, drives the private
// context until every completion and the closed signal have arrived, and then
// releases it. Nothing is freed while a callback can still run.
#define CLOSE_BUDGET_US (500 * 1000)
#define CLOSE_HARD_US (3 * 1000 * 1000)

enum { TD_PARKED, TD_ARMED, TD_DISARMED, TD_HANDOFF };

static void finish_teardown(Bus *bus);

static gboolean closed_and_idle(Bus *bus) { return bus->pending == 0 && bus->closed; }
static gboolean idle(Bus *bus) { return bus->pending == 0; }

static void td_release(Bus *bus) {
    if (!bus->td_ready) return;
    close(bus->td_fd);
    g_mutex_clear(&bus->td_lock);
    g_cond_clear(&bus->td_cond);
    bus->td_ready = FALSE;
}

static gpointer teardown_main(gpointer data) {
    Bus *bus = data;
    g_mutex_lock(&bus->td_lock);
    while (bus->td_cmd == TD_PARKED) g_cond_wait(&bus->td_cond, &bus->td_lock);
    if (bus->td_cmd == TD_ARMED) {
        while (bus->td_cmd == TD_ARMED &&
               g_cond_wait_until(&bus->td_cond, &bus->td_lock, bus->td_end)) {}
        if (bus->td_cmd == TD_ARMED) { // Budget spent: cut the transport.
            shutdown(bus->td_fd, SHUT_RDWR);
            while (bus->td_cmd == TD_ARMED) g_cond_wait(&bus->td_cond, &bus->td_lock);
        }
    }
    gboolean take_over = bus->td_cmd == TD_HANDOFF;
    g_mutex_unlock(&bus->td_lock);
    if (take_over) {
        // The transport is cut, so completion does not depend on the peer.
        while (!closed_and_idle(bus))
            if (!g_main_context_iteration(bus->context, FALSE)) g_usleep(1000);
        td_release(bus);
        finish_teardown(bus);
    }
    return NULL;
}

static int duplicate_fd(Bus *bus, int fd) {
#ifdef MIKUI_ATSPI_TESTING
    if (bus->dup_fd) return bus->dup_fd(fd);
#endif
    (void)bus;
    return fcntl(fd, F_DUPFD_CLOEXEC, 3);
}

static GThread *spawn_thread(Bus *bus, GThreadFunc function, gpointer data) {
#ifdef MIKUI_ATSPI_TESTING
    if (bus->spawn) return bus->spawn(function, data);
#endif
    (void)bus;
    return g_thread_try_new("mikui-atspi-teardown", function, data, NULL);
}

// Acquire the descriptor and thread close will need. False leaves nothing held.
static gboolean teardown_acquire(Bus *bus) {
    GIOStream *stream = bus->connection ? g_dbus_connection_get_stream(bus->connection) : NULL;
    if (!G_IS_SOCKET_CONNECTION(stream)) return FALSE;
    int fd = g_socket_get_fd(g_socket_connection_get_socket(G_SOCKET_CONNECTION(stream)));
    int own = fd >= 0 ? duplicate_fd(bus, fd) : -1;
    if (own < 0) return FALSE;
    g_mutex_init(&bus->td_lock);
    g_cond_init(&bus->td_cond);
    bus->td_cmd = TD_PARKED;
    bus->td_fd = own;
    bus->td_ready = TRUE;
    bus->td_thread = spawn_thread(bus, teardown_main, bus);
    if (!bus->td_thread) {
        td_release(bus);
        return FALSE;
    }
    return TRUE;
}

static void td_command(Bus *bus, int cmd) {
    g_mutex_lock(&bus->td_lock);
    bus->td_cmd = cmd;
    if (cmd == TD_ARMED) bus->td_end = g_get_monotonic_time() + CLOSE_BUDGET_US;
    g_cond_signal(&bus->td_cond);
    g_mutex_unlock(&bus->td_lock);
}

// Cut the transport from the owner thread, which is also the only one that
// closes it. Only used for an attachment that failed before it was exposed, and
// for the owner's hard deadline.
static void abandon_transport(Bus *bus) {
    GIOStream *stream = bus->connection ? g_dbus_connection_get_stream(bus->connection) : NULL;
    if (G_IS_SOCKET_CONNECTION(stream))
        g_socket_shutdown(g_socket_connection_get_socket(G_SOCKET_CONNECTION(stream)),
                          TRUE, TRUE, NULL);
}

static void flush_done(GObject *source, GAsyncResult *result, gpointer data) {
    Bus *bus = data;
    g_dbus_connection_flush_finish(G_DBUS_CONNECTION(source), result, NULL);
    bus->pending--;
}

static void unembed_done(GObject *source, GAsyncResult *result, gpointer data) {
    Bus *bus = data;
    g_autoptr(GVariant) reply =
        g_dbus_connection_call_finish(G_DBUS_CONNECTION(source), result, NULL);
    bus->pending--;
}

#ifdef MIKUI_ATSPI_TESTING
static gboolean delayed_close_done(gpointer data) {
    Bus *bus = data;
    bus->pending--;
    return G_SOURCE_REMOVE;
}
#endif

static void close_done(GObject *source, GAsyncResult *result, gpointer data) {
    Bus *bus = data;
    g_dbus_connection_close_finish(G_DBUS_CONNECTION(source), result, NULL);
#ifdef MIKUI_ATSPI_TESTING
    if (bus->close_delay_us) { // Complete late, as a loaded GIO worker might.
        GSource *late = g_timeout_source_new(bus->close_delay_us / 1000);
        g_source_set_callback(late, delayed_close_done, bus, NULL);
        g_source_attach(late, bus->context);
        g_source_unref(late);
        return;
    }
#endif
    bus->pending--;
}

static gboolean wait_for(Bus *bus, gboolean (*done)(Bus *), gint64 deadline) {
    while (!done(bus)) {
        if (g_get_monotonic_time() >= deadline) return FALSE;
        if (!g_main_context_iteration(bus->context, FALSE)) g_usleep(1000);
    }
    return TRUE;
}

// Release everything. Only called once no callback can run any more.
static void finish_teardown(Bus *bus) {
    if (bus->connection) {
        g_clear_object(&bus->registry);
        // The queued closed signal still owns the connection, which in turn owns
        // our context. With ingress cut off, dispatch the remaining subtree
        // lookups and their deferred calls, then release backing data.
        dispatch_pending(bus);
        g_signal_handlers_disconnect_by_data(bus->connection, bus);
        g_object_unref(bus->connection);
    }
    g_main_context_unref(bus->context);
    g_clear_pointer(&bus->desktop, g_variant_unref);
    g_clear_pointer(&bus->info, g_dbus_node_info_unref);
    g_clear_pointer(&bus->order, g_ptr_array_unref);
    g_clear_pointer(&bus->frame, g_hash_table_unref);
    g_free(bus->active_path);
    g_free(bus->title);
    g_free(bus);
}

// Close a connection that was never exposed (attach failed): the transport is
// cut first, so the close completes locally and the owner can drain it.
static void abort_attach(Bus *bus) {
    bus->closing = TRUE;
    bus->accept = FALSE;
    bus->request = 0;
    if (bus->connection) {
        abandon_transport(bus);
        g_main_context_push_thread_default(bus->context);
        bus->pending++;
        g_dbus_connection_close(bus->connection, NULL, close_done, bus);
        while (!closed_and_idle(bus))
            if (!g_main_context_iteration(bus->context, FALSE)) g_usleep(1000);
        g_main_context_pop_thread_default(bus->context);
    }
    finish_teardown(bus);
}

void mikui_atspi_close(Bus *bus) {
    if (!bus->td_ready) { // Never fully attached.
        abort_attach(bus);
        return;
    }
    gint64 hard = g_get_monotonic_time() + CLOSE_HARD_US;
#ifdef MIKUI_ATSPI_TESTING
    if (bus->hard_us) hard = g_get_monotonic_time() + bus->hard_us;
#endif
    td_command(bus, TD_ARMED);
    g_main_context_push_thread_default(bus->context);
    gboolean live = TRUE;
    // Use the retained path: a withdrawn tree has no frame left to look up.
    if (bus->announced_active && bus->active_path) {
        set_active(bus, bus->active_path, FALSE);
        // GIO queues signals and drops them on close, so try to deliver them first.
        bus->pending++;
        g_dbus_connection_flush(bus->connection, NULL, flush_done, bus);
        live = wait_for(bus, idle, hard);
    }
    bus->closing = TRUE;
    bus->accept = FALSE;
    bus->request = 0;
    if (bus->cache_registration)
        g_dbus_connection_unregister_object(bus->connection, bus->cache_registration);
    if (bus->registration)
        g_dbus_connection_unregister_subtree(bus->connection, bus->registration);
    if (live && bus->desktop) {
#ifdef MIKUI_ATSPI_TESTING
        if (bus->unembeds) ++*bus->unembeds;
#endif
        bus->pending++;
        g_dbus_connection_call(bus->connection, REGISTRY, ROOT, ATSPI_DBUS_INTERFACE_SOCKET,
            "Unembed", g_variant_new("((so))", unique(bus), ROOT), G_VARIANT_TYPE_UNIT,
            G_DBUS_CALL_FLAGS_NONE, 2000, NULL, unembed_done, bus);
        live = wait_for(bus, idle, hard);
    }
    if (!live) shutdown(bus->td_fd, SHUT_RDWR); // let the takeover's wait end
    bus->pending++;
    g_dbus_connection_close(bus->connection, NULL, close_done, bus);
    if (live) live = wait_for(bus, closed_and_idle, hard);
    g_main_context_pop_thread_default(bus->context);
    if (live) {
        td_command(bus, TD_DISARMED);
        g_thread_join(bus->td_thread);
        td_release(bus);
        finish_teardown(bus);
        return;
    }
    // Completions are still outstanding past the hard deadline: the parked
    // thread takes the whole bridge over and releases it when they arrive.
    GThread *owner = bus->td_thread;
    td_command(bus, TD_HANDOFF);
    g_thread_unref(owner);
}

static GDBusConnection *connect_bus(GMainContext *context) {
    const char *address = g_getenv("AT_SPI_BUS_ADDRESS");
    g_autoptr(GVariant) result = NULL;
    if (!address || !*address) {
        g_autoptr(GDBusConnection) session = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, NULL);
        if (!session) return NULL;
        result = g_dbus_connection_call_sync(session, "org.a11y.Bus", "/org/a11y/bus",
            "org.a11y.Bus", "GetAddress", NULL, G_VARIANT_TYPE("(s)"),
            G_DBUS_CALL_FLAGS_NONE, 2000, NULL, NULL);
        if (!result) return NULL;
        g_variant_get(result, "(&s)", &address);
    }
    // Never bind the process-wide session bus to the attachment's context.
    g_main_context_push_thread_default(context);
    GDBusConnection *connection = g_dbus_connection_new_for_address_sync(address,
        G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION,
        NULL, NULL, NULL);
    g_main_context_pop_thread_default(context);
    return connection;
}

static GDBusProxy *registry_proxy(GDBusConnection *connection) {
    return g_dbus_proxy_new_sync(connection,
        G_DBUS_PROXY_FLAGS_DO_NOT_LOAD_PROPERTIES | G_DBUS_PROXY_FLAGS_DO_NOT_CONNECT_SIGNALS |
        G_DBUS_PROXY_FLAGS_DO_NOT_AUTO_START, NULL, REGISTRY, ROOT,
        ATSPI_DBUS_INTERFACE_SOCKET, NULL, NULL);
}

// Attach a freshly zeroed bridge. Tests pass one carrying per-bridge seams.
static Bus *attach(Bus *bus, const char *title) {
    static const GDBusSubtreeVTable subtree = {
        .enumerate = enumerate, .introspect = introspect, .dispatch = dispatch
    };
    bus->context = g_main_context_new();
    bus->title = g_strdup(title);
    bus->info = g_dbus_node_info_new_for_xml(xml, NULL);
    mikui_atspi_begin(bus);
    mikui_atspi_commit(bus);
    GDBusConnection *connection = connect_bus(bus->context);
    if (connection) own_connection(bus, connection);
    // Acquire what teardown needs before anything is exposed or registered.
    if (bus->connection && !teardown_acquire(bus)) {
        abort_attach(bus);
        return NULL;
    }
    g_main_context_push_thread_default(bus->context);
    if (bus->connection && bus->info)
        bus->registry = registry_proxy(bus->connection);
    if (bus->registry)
        bus->registration = g_dbus_connection_register_subtree(bus->connection, BASE,
            &subtree, G_DBUS_SUBTREE_FLAGS_DISPATCH_TO_UNENUMERATED_NODES, bus, NULL, NULL);
    static const GDBusInterfaceVTable cache = { .method_call = method_call };
    if (bus->registration)
        bus->cache_registration = g_dbus_connection_register_object(bus->connection, CACHE,
            g_dbus_node_info_lookup_interface(bus->info, ATSPI_DBUS_INTERFACE_CACHE),
            &cache, bus, NULL, NULL);
    g_main_context_pop_thread_default(bus->context);
    if (bus->cache_registration) {
        g_autoptr(GVariant) result = socket_call(bus, "Embed", G_VARIANT_TYPE("((so))"));
        if (result) {
            bus->desktop = g_variant_get_child_value(result, 0);
            return bus;
        }
    }
    mikui_atspi_close(bus);
    return NULL;
}

Bus *mikui_atspi_connect(const char *title) {
    return attach(g_new0(Bus, 1), title);
}
