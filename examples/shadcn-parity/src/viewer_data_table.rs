//! Payments from the shadcn/ui Base Nova data-table demo (MIT).
use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{
    data_table::{TableAction, TableController},
    Button, ButtonIconPosition, ButtonSize, Checkbox, DataTableView, Field, FieldOrientation,
    Popover, TableCell, TableRow, TextField, View,
};
use mikui_core::headless::ButtonVariant;

struct Labels {
    filter_emails: &'static str,
    columns: &'static str,
    status: &'static str,
    email: &'static str,
    amount: &'static str,
    actions: &'static str,
    copy_payment_id: &'static str,
    view_customer: &'static str,
    view_payment_details: &'static str,
    select_all: &'static str,
    select_row: &'static str,
    open_menu: &'static str,
    no_results: &'static str,
    rows_selected: &'static str,
    rows_selected_suffix: &'static str,
    previous: &'static str,
    next: &'static str,
    success: &'static str,
    processing: &'static str,
    failed: &'static str,
}

fn labels(language: &str) -> Labels {
    match language {
        "ar" => Labels {
            filter_emails: "تصفية البريد الإلكتروني...",
            columns: "الأعمدة",
            status: "الحالة",
            email: "البريد الإلكتروني",
            amount: "المبلغ",
            actions: "الإجراءات",
            copy_payment_id: "نسخ معرف الدفع",
            view_customer: "عرض العميل",
            view_payment_details: "عرض تفاصيل الدفع",
            select_all: "تحديد الكل",
            select_row: "تحديد الصف",
            open_menu: "فتح القائمة",
            no_results: "لا توجد نتائج.",
            rows_selected: "من",
            rows_selected_suffix: "صف(وف) محدد.",
            previous: "السابق",
            next: "التالي",
            success: "ناجح",
            processing: "قيد المعالجة",
            failed: "فشل",
        },
        "he" => Labels {
            filter_emails: "סנן אימיילים...",
            columns: "עמודות",
            status: "סטטוס",
            email: "אימייל",
            amount: "סכום",
            actions: "פעולות",
            copy_payment_id: "העתק מזהה תשלום",
            view_customer: "צפה בלקוח",
            view_payment_details: "צפה בפרטי תשלום",
            select_all: "בחר הכל",
            select_row: "בחר שורה",
            open_menu: "פתח תפריט",
            no_results: "אין תוצאות.",
            rows_selected: "מתוך",
            rows_selected_suffix: "שורות נבחרו.",
            previous: "הקודם",
            next: "הבא",
            success: "הצליח",
            processing: "מעבד",
            failed: "נכשל",
        },
        _ => Labels {
            filter_emails: "Filter emails...",
            columns: "Columns",
            status: "Status",
            email: "Email",
            amount: "Amount",
            actions: "Actions",
            copy_payment_id: "Copy payment ID",
            view_customer: "View customer",
            view_payment_details: "View payment details",
            select_all: "Select all",
            select_row: "Select row",
            open_menu: "Open menu",
            no_results: "No results.",
            rows_selected: "of",
            rows_selected_suffix: "row(s) selected.",
            previous: "Previous",
            next: "Next",
            success: "Success",
            processing: "Processing",
            failed: "Failed",
        },
    }
}
const PAYMENTS: [(&str, &str, u32); 5] = [
    ("m5gr84i9", "ken99@example.com", 316),
    ("3u1reuv4", "abe45@example.com", 242),
    ("derv1ws0", "monserrat44@example.com", 837),
    ("5kma53ae", "silas22@example.com", 874),
    ("bhqecj4p", "carmella@example.com", 721),
];

fn column_picker(controller: &TableController, t: &Labels) -> Popover {
    let trigger = Button::new(t.columns)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default)
        .icon(
            ButtonIconPosition::End,
            document(r#"<path d="m6 9 6 6 6-6"/>"#),
        );
    [t.status, t.email, t.amount].into_iter().enumerate().fold(
        Popover::new(t.columns, t.columns).trigger_button(trigger),
        |picker, (index, name)| {
            let target = controller.clone();
            picker.child(
                Field::new(
                    name,
                    Checkbox::new()
                        .nova()
                        .default_checked(true)
                        .on_change(move |on| target.request(TableAction::Column(index + 1, on))),
                )
                .orientation(FieldOrientation::Horizontal),
            )
        },
    )
}
fn payments(language: &str) -> DataTableView {
    let labels = labels(language);
    let controls = TableController::default();
    let sort = controls.clone();
    let sort_button = Button::new(labels.email)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Default)
        .icon(
            ButtonIconPosition::End,
            document(r#"<path d="M8 20V4m-4 4 4-4 4 4M16 4v16m-4-4 4 4 4-4"/>"#),
        )
        .on_press(move || sort.request(TableAction::Sort));
    let header = TableRow::new()
        .cell(
            TableCell::header().class("w-8").child(
                Checkbox::new()
                    .nova()
                    .select_all_rows()
                    .accessible_name(labels.select_all),
            ),
        )
        .cell(TableCell::header_text(labels.status))
        .cell(TableCell::header().child(sort_button))
        .cell(TableCell::header_text(labels.amount))
        .cell(TableCell::header().class("w-10"));
    let filter = TextField::new("")
        .placeholder(labels.filter_emails)
        .class("flex-1 max-w-96");
    let mut table = DataTableView::new(
        controls.clone(),
        filter,
        column_picker(&controls, &labels),
        header,
    )
    .labels(
        &format!(
            "{{selected}} {} {{total}} {}",
            labels.rows_selected, labels.rows_selected_suffix
        ),
        labels.previous,
        labels.next,
        labels.no_results,
    );
    for ((id, email, amount), status) in PAYMENTS.into_iter().zip([
        labels.success,
        labels.success,
        labels.processing,
        labels.success,
        labels.failed,
    ]) {
        let action=Button::new("").size(ButtonSize::IconXs).variant(ButtonVariant::Ghost).accessible_name(labels.open_menu)
        .icon(ButtonIconPosition::Start,document(r#"<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>"#)).on_press(||{});
        let price = if language == "en" {
            format!("${amount}.00")
        } else {
            format!("{amount}٫٠٠ US$")
                .chars()
                .map(|ch| {
                    ch.to_digit(10)
                        .and_then(|n| char::from_u32(0x660 + n))
                        .unwrap_or(ch)
                })
                .collect()
        };
        let row = TableRow::new()
            .cell(
                TableCell::new().child(
                    Checkbox::new()
                        .nova()
                        .select_table_row()
                        .accessible_name(labels.select_row),
                ),
            )
            .cell(TableCell::text(status))
            .cell(TableCell::text(email))
            .cell(TableCell::text(price))
            .cell(TableCell::new().child(action));
        table = table.row(id, email, row);
    }
    table
}
fn demo() -> DataTableView {
    payments("en")
}
fn rtl() -> View {
    localized(|language| View::new().class("w-full").child(payments(language)))
}
pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-data-table-rows.json"))
        .sample("demo", demo())
        .sample("rtl", rtl())
        .finish()
}
fn menu(language: &str, id: String) -> mikui_core::headless::Dropdown {
    #[cfg(target_arch = "wasm32")]
    use mikui_core::platform::PlatformHost;
    let t = labels(language);
    mikui_core::headless::Dropdown::builder()
        .item_disabled(t.actions)
        .item(t.copy_payment_id)
        .item(t.view_customer)
        .item(t.view_payment_details)
        .on_select(move |index| {
            if index == 1 {
                #[cfg(not(target_arch = "wasm32"))]
                let _ = &id;
                #[cfg(target_arch = "wasm32")]
                let _ = mikui_web::platform::WebPlatformHost::new().copy_to_clipboard(&id);
            }
        })
        .build()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_menus(
    app: &mikui_core::components::Mikui,
) -> Vec<mikui_web::canvas::CanvasDropdown> {
    let tree = app.tree();
    let mut menus = Vec::new();
    for (index, binding) in tree
        .nodes()
        .filter_map(|n| mikui_core::components::data_table::binding(tree, n.id))
        .enumerate()
    {
        let language = if index == 0 {
            "en"
        } else {
            super::viewer_rtl::language_code()
        };
        for row in binding.model.rows() {
            let action = tree
                .get(row.node)
                .and_then(|n| n.children.last())
                .and_then(|id| tree.get(*id))
                .and_then(|n| n.children.first());
            if let Some(&button) = action {
                menus.push(
                    mikui_web::canvas::CanvasDropdown::new(
                        button,
                        menu(language, row.identity.clone()),
                    )
                    .width(176.0),
                );
            }
        }
    }
    menus
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_menus() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::dropdown::{WebDropdown, WebDropdownLayer};
    use wasm_bindgen::{JsCast, JsValue};
    thread_local! {static MENUS: std::cell::RefCell<Vec<WebDropdown>> =const{std::cell::RefCell::new(Vec::new())};}
    let document = web_sys::window().unwrap().document().unwrap();
    let layer = WebDropdownLayer::new(&document)?;
    for (example, language) in [("demo", "en"), ("rtl", super::viewer_rtl::language_code())] {
        let triggers =
            document.query_selector_all(&format!(".sample-id-{example} tbody button.btn"))?;
        for (i, (id, _, _)) in PAYMENTS.iter().enumerate() {
            let button = triggers
                .item(i as u32)
                .ok_or_else(|| JsValue::from_str("Missing payment action"))?;
            let parent = button
                .parent_element()
                .ok_or_else(|| JsValue::from_str("Missing payment cell"))?;
            let dropdown = WebDropdown::with_trigger(
                &layer,
                button.dyn_into()?,
                menu(language, id.to_string()),
            )?;
            parent.append_child(&dropdown.element())?;
            MENUS.with_borrow_mut(|m| m.push(dropdown));
        }
    }
    Ok(())
}

#[test]
fn localized_action_menus_skip_the_heading() {
    for language in ["en", "ar", "he"] {
        let actions = menu(language, PAYMENTS[0].0.into());
        assert_eq!(actions.len(), 4);
        assert!(actions.items()[0].is_disabled());
        assert_eq!(actions.items()[1].label(), labels(language).copy_payment_id);
    }
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn debug_data_tables(canvas: &mikui_web::canvas::CanvasHandle) -> String {
    use mikui_runtime::NodeKind;
    use serde_json::json;
    canvas.inspect(|tree, layouts| {
        let center = |id| {
            layouts.iter().find(|l| l.node == id).map(|layout| {
                let p = layout.rect.center();
                json!({"x":p.x,"y":p.y})
            })
        };
        let result=tree.nodes().filter_map(|node|{
            let data=mikui_core::components::data_table::binding(tree, node.id)?;
            let sort=tree.get(data.table)?.children.first().and_then(|id|tree.get(*id))?.children.first().and_then(|id|tree.get(*id))?
                .children.iter().filter_map(|id|tree.get(*id)).flat_map(|cell|cell.children.iter()).find(|id|tree.get(**id).is_some_and(|node|matches!(node.kind,NodeKind::Button(_))));
            let NodeKind::Text(summary)=&tree.get(data.summary)?.kind else{return None};
            let rows=tree.get(data.body)?.children.iter().filter_map(|id|{
                let row=tree.get(*id)?;
                if row.resolved.hidden {return None;}
                let key=&data.model.rows().iter().find(|r|r.node==*id)?.key;
                let cells=row.children.iter().filter_map(|&id|tree.get(id)).flat_map(|cell|cell.children.iter()).copied().collect::<Vec<_>>();
                Some(json!({"key":key,"select":cells.first().and_then(|id|center(*id)),"action":cells.last().and_then(|id|center(*id))}))
            }).collect::<Vec<_>>();
            Some(json!({"rows":rows,"query":data.model.filter(),"filter":center(data.filter),"sort":sort.and_then(|id|center(*id)),
                "summary":summary.content,"hidden":data.model.hidden_columns()}))
        }).collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    })
}
