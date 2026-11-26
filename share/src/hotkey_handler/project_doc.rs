use aircraft_types::others::ProjectSalesRow;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(crate) fn select_item_name(rows: &[ProjectSalesRow], project_no: &str) -> Result<String> {
    rows.iter()
        .find(|r| r.project_no == project_no)
        .map(|r| r.item_c_name.clone())
        .ok_or_else(|| format!("未找到项目编号 {} 对应的记录", project_no).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(project_no: &str, item_c_name: &str) -> ProjectSalesRow {
        ProjectSalesRow {
            project_no: project_no.into(),
            item_c_name: item_c_name.into(),
            category: "battery".into(),
        }
    }

    #[test]
    fn select_item_name_exact_match() {
        let rows = vec![
            row("SEKGZ202510240660", "电池/电芯"),
            row("SEKGZ202510240661", "包装件"),
        ];
        assert_eq!(
            select_item_name(&rows, "SEKGZ202510240661").unwrap(),
            "包装件"
        );
    }

    #[test]
    fn select_item_name_missing_is_error() {
        let rows = vec![row("SEKGZ202510240660", "电池/电芯")];
        assert!(select_item_name(&rows, "SEKGZ202510240999").is_err());
    }
}
