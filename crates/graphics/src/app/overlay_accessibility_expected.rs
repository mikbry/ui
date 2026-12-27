// The shared tree of each open overlay: role, name, description, state, focus
// rank, actions and owner, one element per line in reading order.
pub(super) fn listing(name: &str) -> Option<&'static str> {
    Some(match name {
        "Context Menu (items)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Group "Target" focus=0 <- Custom(context_menu_trigger) <trigger>
      Menu "Target" <- Custom(context_menu_trigger) <trigger>
      MenuItem "Copy" actions=[Press] <- Custom(context_menu_trigger) <trigger>
      MenuItem "Unavailable" disabled <- Custom(context_menu_trigger) <trigger>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Context Menu (rich entries)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Group "Target" focus=0 <- Custom(rich_context_menu_trigger) <trigger>
      Menu "Target" <- Custom(rich_context_menu_trigger) <trigger>
      MenuItem "Copy" desc="Ctrl+C" actions=[Press] <- Custom(rich_context_menu_trigger) <trigger>
      MenuItem "Unavailable" disabled <- Custom(rich_context_menu_trigger) <trigger>
      StaticText "View" <- Custom(rich_context_menu_trigger) <trigger>
      MenuItemCheckbox(true) "Ticked" actions=[Press] <- Custom(rich_context_menu_trigger) <trigger>
      MenuItem "More" actions=[Press] <- Custom(rich_context_menu_trigger) <trigger>
      Menu "More" <- Custom(rich_context_menu_trigger) <trigger>
      MenuItem "Nested" actions=[Press] <- Custom(rich_context_menu_trigger) <trigger>
      MenuItemRadio(true) "Small" actions=[Press] <- Custom(rich_context_menu_trigger) <trigger>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Dropdown Menu" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Menu" focus=0 actions=[Press] <- Button(Menu) <trigger>
    Menu "Menu" <- View <panel>
      ScrollView - focus=1 <- ScrollArea
        MenuItem "Copy" focus=2 actions=[Press] <- View
        MenuItem "Unavailable" disabled <- View
        MenuItemCheckbox(true) "Ticked" actions=[Press] <- View
        Generic - <- View
          MenuItem "More" actions=[Press] <- View
  Button "After" focus=3 actions=[Press] <- Button(After)
"#
        }
        "Dropdown Menu submenu" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Menu" focus=0 actions=[Press] <- Button(Menu)
    Menu "Menu" <- View
      ScrollView - focus=1 <- ScrollArea
        MenuItem "Copy" actions=[Press] <- View
        MenuItem "Unavailable" disabled <- View
        MenuItemCheckbox(true) "Ticked" actions=[Press] <- View
        Generic - <- View
          MenuItem "More" focus=2 actions=[Press] <- View <trigger>
          Menu "More" <- View <panel>
            ScrollView - focus=3 <- ScrollArea
              MenuItem "Nested" focus=4 actions=[Press] <- View
  Button "After" focus=5 actions=[Press] <- Button(After)
"#
        }
        "Menubar (MenubarMenu)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  MenuBar "Commands" focus=0 <- Custom(menubar) <trigger>
    MenuItem "File" actions=[Press] <- Custom(menubar) <trigger>
    Menu "File" <- Custom(menubar) <trigger>
    MenuItem "Open" actions=[Press] <- Custom(menubar) <trigger>
    MenuItem "Unavailable" disabled <- Custom(menubar) <trigger>
    MenuItem "Edit" actions=[Press] <- Custom(menubar) <trigger>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Menubar (MenubarPanel)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  MenuBar "Commands" <- View
    Generic - <- View
      MenuItem "File" focus=0 actions=[Press] <- View <trigger>
      Menu "File" <- View <panel>
        ScrollView - focus=1 <- ScrollArea
          Generic - <- View
            MenuItem "Copy" actions=[Press] <- View
            MenuItem "Unavailable" disabled <- View
            MenuItemCheckbox(true) "Ticked" actions=[Press] <- View
            Generic - <- View
              MenuItem "More" actions=[Press] <- View
    Generic - <- View
      MenuItem "Edit" actions=[Press] <- View
  Button "After" focus=2 actions=[Press] <- Button(After)
"#
        }
        "Select (Select::new().option)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    ComboBox - focus=0 actions=[Press] <- Custom(select) <panel>
    ListBox - <- View
      ScrollView - <- ScrollArea
        ListBoxOption(true) "One" focus=1 actions=[Press] <- View
          Generic - <- View
            StaticText "One" <- Text(One)
        ListBoxOption(false) "Two" actions=[Press] <- View
          Generic - <- View
            StaticText "Two" <- Text(Two)
  Button "After" focus=2 actions=[Press] <- Button(After)
"#
        }
        "Select (Select::native)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  ComboBox "Fruit" focus=0 actions=[Press] <- Custom(select) <panel>
    ListBox "Fruit" <- Custom(select) <panel>
    ListBoxOption(true) "Apple" actions=[Press] <- Custom(select) <panel>
    StaticText "Stone" <- Custom(select) <panel>
    ListBoxOption(false) "Plum" actions=[Press] <- Custom(select) <panel>
    StaticText "Gone" <- Custom(select) <panel>
    ListBoxOption(false) "Mango" disabled <- Custom(select) <panel>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Tooltip (Tooltip::new().trigger, painted by the walker)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Save" desc="Saves it" focus=0 actions=[Press] <- Button(Save) <trigger>
    Tooltip "Saves it" <- Custom(tooltip) <panel>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Tooltip (host-controlled, visible)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Button "After" focus=0 actions=[Press] <- Button(After)
  Tooltip "Saves it" <- Custom(tooltip) <panel>
"#
        }
        "Alert Dialog (no size)" => {
            r#"  AlertDialog "Delete it?" desc="This is final" <- View <panel>
    Heading(2) "Delete it?" <- Text(Delete it?)
    StaticText "This is final" <- Text(This is final)
    Button "Cancel" focus=0 actions=[Press] <- Button(Cancel)
    Button "Continue" focus=1 actions=[Press] <- Button(Continue)
"#
        }
        "Alert Dialog (size)" => {
            r#"  AlertDialog "Delete it?" desc="This is final" <- View <panel>
    Heading(2) "Delete it?" <- Text(Delete it?)
    StaticText "This is final" <- Text(This is final)
    Button "Cancel" focus=0 actions=[Press] <- Button(Cancel)
    Button "Continue" focus=1 actions=[Press] <- Button(Continue)
"#
        }
        "Dialog" => {
            r#"  Dialog "Edit profile" desc="Change it" <- View <panel>
    Heading(2) "Edit profile" <- Text(Edit profile)
    StaticText "Change it" <- Text(Change it)
    Generic - <- View
      StaticText "Body copy" <- Text(Body copy)
    Generic - <- View
      Button "Save" focus=0 actions=[Press] <- Button(Save)
    Button "Close" focus=1 actions=[Press] <- Button()
"#
        }
        "Drawer (modal)" => {
            r#"  Dialog "Settings" desc="Change them" <- View <panel>
    Generic - <- View
      Heading(2) "Settings" <- Text(Settings)
      StaticText "Change them" <- Text(Change them)
    ScrollView - focus=0 <- ScrollArea
      StaticText "Body copy" <- Text(Body copy)
    Generic - <- View
      Button "Done" focus=1 actions=[Press] <- Button(Done)
"#
        }
        "Drawer (not modal)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Open" focus=0 actions=[Press] <- Button(Open) <trigger>
    Dialog "Settings" desc="Change them" <- View <panel>
      Generic - <- View
        Heading(2) "Settings" <- Text(Settings)
        StaticText "Change them" <- Text(Change them)
      ScrollView - focus=1 <- ScrollArea
        StaticText "Body copy" <- Text(Body copy)
      Generic - <- View
        Button "Done" focus=2 actions=[Press] <- Button(Done)
  Button "After" focus=3 actions=[Press] <- Button(After)
"#
        }
        "Mobile Sidebar" => {
            r#"  Dialog "Navigation" <- Custom(wgpu_sidebar_panel) <panel>
    Generic - <- View
      Heading(3) "Navigation" <- Text(Navigation)
      Button "Close sidebar" focus=0 actions=[Press] <- Button(Close sidebar)
    ScrollView - focus=1 <- ScrollArea
      Generic - <- View
        Button "Home" focus=2 actions=[Press] <- Button(Home)
"#
        }
        "Menu inside a Drawer" => {
            r#"  Dialog "Settings" <- View
    Generic - <- View
      Heading(2) "Settings" <- Text(Settings)
    ScrollView - focus=0 <- ScrollArea
      Generic - <- View
        Button "Menu" focus=1 actions=[Press] <- Button(Menu) <trigger>
        Menu "Menu" <- View <panel>
          ScrollView - focus=2 <- ScrollArea
            MenuItem "Copy" focus=3 actions=[Press] <- View
"#
        }
        "Alert Dialog over a Drawer" => {
            r#"  AlertDialog "Delete it?" desc="This is final" <- View <panel>
    Heading(2) "Delete it?" <- Text(Delete it?)
    StaticText "This is final" <- Text(This is final)
    Button "Cancel" focus=0 actions=[Press] <- Button(Cancel)
    Button "Continue" focus=1 actions=[Press] <- Button(Continue)
"#
        }
        "Combobox (default)" | "Combobox (multiple)" | "Combobox (popup)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- Custom(combobox) <panel>
    ComboBox "Fruit" focus=0 <- TextField <trigger>
      ListBox "Fruit" <- TextField <trigger>
      ListBoxOption(false) "Apple" actions=[Press] <- TextField <trigger>
      ListBoxOption(false) "Apricot" disabled <- TextField <trigger>
      ListBoxOption(false) "Banana" actions=[Press] <- TextField <trigger>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Hover Card (HoverCard::new)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Profile" focus=0 <- Custom(hover_card_trigger) <trigger>
      Group - <- Custom(hover_card_trigger) <trigger>
      StaticText "Card body" <- Custom(hover_card_trigger) <trigger>
  Button "After" focus=1 actions=[Press] <- Button(After)
"#
        }
        "Toast (ToastViewport + push_toast)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Button "After" focus=0 actions=[Press] <- Button(After)
  Status "Saved" desc="Success" <- Custom(toast_viewport) <panel>
  Button "Mark read" actions=[Press] <- Custom(toast_viewport) <panel>
  Button "Minimise" actions=[Press] <- Custom(toast_viewport) <panel>
  Button "Dismiss" actions=[Press] <- Custom(toast_viewport) <panel>
"#
        }
        "Popover (Popover::with_trigger)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Info" focus=0 actions=[Press] <- Button(Info) <trigger>
    Dialog "Details" desc="Describes it" <- View <panel>
      ScrollView - focus=1 <- ScrollArea
        Generic - <- View
          Generic - <- View
            Heading(3) "Details" <- Text(Details)
            StaticText "Describes it" <- Text(Describes it)
          Button "Apply" focus=2 actions=[Press] <- Button(Apply)
  Button "After" focus=3 actions=[Press] <- Button(After)
"#
        }
        "Popover (Popover::new)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Info" focus=0 actions=[Press] <- Button(Info) <trigger>
    Dialog "Details" <- Custom(popover) <panel>
      Group - <- Card
        Heading(3) "Details" <- Text(Details)
        StaticText "Body copy" <- Text(Body copy)
        Button "Apply" focus=1 actions=[Press] <- Button(Apply)
  Button "After" focus=2 actions=[Press] <- Button(After)
"#
        }
        "Hover Card (with_trigger, open_on_press)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Button "Profile" focus=0 actions=[Press] <- Button(Profile) <trigger>
    Group "Person" <- View <panel>
      ScrollView - focus=1 <- ScrollArea
        Generic - <- View
          Heading(4) "Person" <- Text(Person)
          StaticText "Card body" <- Text(Card body)
          Generic - <- View
            Button "Follow" focus=2 actions=[Press] <- Button(Follow)
  Button "After" focus=3 actions=[Press] <- Button(After)
"#
        }
        "Navigation Menu (component)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Navigation "Main" <- View
    Generic - <- View
      Generic - <- View
        Button "Learn" focus=0 actions=[Press] <- View <trigger>
          StaticText "Learn" <- Text(Learn)
          Generic - <- View
        Group "Learn" <- View <panel>
          ScrollView - focus=1 <- ScrollArea
            Generic - <- View
              Link "Documentation" focus=2 <- View
                StaticText "Documentation" <- Text(Documentation)
              Link "Examples" focus=3 <- View
                StaticText "Examples" <- Text(Examples)
  Button "After" focus=4 actions=[Press] <- Button(After)
"#
        }
        "Navigation Menu (mount_navigation_menu)" => {
            r#"  StaticText "Text before" <- Text(Text before)
  Generic - <- View
    Navigation "Main" <- Custom(navigation_menu) <panel>
      Button "Learn" focus=0 actions=[Press] <- Custom(navigation_control) <trigger>
      Link "Documentation" focus=1 actions=[Press] <- Custom(navigation_control)
  Button "After" focus=2 actions=[Press] <- Button(After)
"#
        }
        "Drawer (centered from 768px)" => {
            r#"  Dialog "Settings" desc="Change them" <- View <panel>
    Generic - <- View
      Heading(2) "Settings" <- Text(Settings)
      StaticText "Change them" <- Text(Change them)
    ScrollView - focus=0 <- ScrollArea
      StaticText "Body copy" <- Text(Body copy)
    Generic - <- View
      Button "Done" focus=1 actions=[Press] <- Button(Done)
    Button "Close" focus=2 actions=[Press] <- Button()
"#
        }
        "Drawer (the same, below 768px)" => {
            r#"  Dialog "Settings" desc="Change them" <- View <panel>
    Generic - <- View
      Heading(2) "Settings" <- Text(Settings)
      StaticText "Change them" <- Text(Change them)
    ScrollView - focus=0 <- ScrollArea
      StaticText "Body copy" <- Text(Body copy)
    Generic - <- View
      Button "Done" focus=1 actions=[Press] <- Button(Done)
"#
        }
        _ => return None,
    })
}
