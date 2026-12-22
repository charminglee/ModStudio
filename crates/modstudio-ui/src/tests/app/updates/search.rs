use super::*;

impl ModStudioApp {
    pub(in crate::app) fn pending_mod_search(&mut self, query: &str, page: u32) -> Uuid {

        let Some((
            VersionTarget::Manage {
                search: Some(search), ..
            },
            FileChoices::Empty,
        )) = self.version_selection_mut()
        else {

            panic!("应正在按名称搜索");
        };

        assert_eq!(search.query, query);

        assert_eq!(search.page, page);

        assert!(matches!(search.results, DetailRequest::Loading));

        search.ticket
    }

    pub(in crate::app) fn answer_mod_search(&mut self, ticket: Uuid, ids: &[u64], next: Option<u32>) {

        let search = self.active_mod_search(ticket).unwrap();

        let hits = ids
            .iter()
            .map(|&id| ModSearchHit {
                id,
                name: "示例".into(),
                author: format!("作者 {id}"),
            })
            .collect();

        search.results = DetailRequest::Ready(Rc::new((hits, next)));
    }

    pub(in crate::app) fn reject_mod_search(&mut self, ticket: Uuid) {

        let search = self.active_mod_search(ticket).unwrap();

        search.results = DetailRequest::Error("搜索社区模组失败，请重试。".into());
    }

    pub(in crate::app) fn assert_search_expired(&mut self, ticket: Uuid) {

        assert!(self.active_mod_search(ticket).is_none());
    }
}
