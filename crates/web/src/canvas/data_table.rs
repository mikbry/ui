use mikui_runtime::NodeKind;
use serde_json::json;

impl super::CanvasHandle {
    /// Query the actual row order, filter and visible controls for integration checks.
    pub fn debug_data_tables(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let center = |id| {
            app.layouts.iter().find(|l| l.node == id).map(|layout| {
                let p = layout.rect.center();
                json!({"x":p.x,"y":p.y})
            })
        };
        let result=app.data_tables.iter().filter_map(|&id|{
            let data=tree.data_table(id)?;
            let sort=tree.get(data.table)?.children.first().and_then(|id|tree.get(*id))?.children.first().and_then(|id|tree.get(*id))?
                .children.iter().filter_map(|id|tree.get(*id)).flat_map(|cell|cell.children.iter()).find(|id|tree.get(**id).is_some_and(|node|matches!(node.kind,NodeKind::Button(_))));
            let NodeKind::Text(summary)=&tree.get(data.summary)?.kind else{return None};
            let rows=tree.get(data.body)?.children.iter().filter_map(|id|{
                let row=tree.get(*id)?;
                if row.resolved.hidden {return None;}
                let key=&data.rows.iter().find(|r|r.node==*id)?.key;
                let cells=row.children.iter().filter_map(|&id|tree.get(id)).flat_map(|cell|cell.children.iter()).copied().collect::<Vec<_>>();
                Some(json!({"key":key,"select":cells.first().and_then(|id|center(*id)),"action":cells.last().and_then(|id|center(*id))}))
            }).collect::<Vec<_>>();
            Some(json!({"rows":rows,"query":data.query,"filter":center(data.filter),"sort":sort.and_then(|id|center(*id)),
                "summary":summary.content,"hidden":data.hidden}))
        }).collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    }
}
