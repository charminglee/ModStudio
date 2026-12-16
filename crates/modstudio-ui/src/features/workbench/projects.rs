//! 工作台 UE 5.6 模组项目视图：项目创建／打开、引擎与工程绑定、资产清单、Files 素材库回收站与异步烘焙校验。

use crate::app::Session;
use modstudio_core::logger::AppLogger;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::feedback::InlineNotice;
use modstudio_workbench::projects::{
    WorkbenchProject, add_project_assets, bind_engine, bind_uproject, build_project,
    create_project, import_project_files, open_project, remove_project_asset, trash_project_file,
};
use tokio::sync::mpsc;

use super::WorkbenchPage;
use crate::assets::svg_icon;
use modstudio_ui_kit::theme::ThemeManager;

#[derive(Default)]
pub(super) struct ProjectsViewState {
    project: Option<Arc<WorkbenchProject>>,
    activity: Option<Activity>,
    notice: Option<String>,
    asset_scroll: gpui::UniformListScrollHandle,
    file_scroll: gpui::UniformListScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Editing,
    Building,
}

#[derive(Clone, Copy)]
enum ProjectList {
    Assets,
    Files,
}

enum ProjectAction {
    Create(PathBuf),
    Open(PathBuf),
    BindEngine(PathBuf),
    BindUproject(PathBuf),
    Add(ProjectList, Vec<PathBuf>),
    Remove(ProjectList, String),
    Build,
}

impl ProjectAction {
    fn label(&self) -> &'static str {
        match self {
            Self::Create(_) => "新建模组项目",
            Self::Open(_) => "打开模组项目",
            Self::BindEngine(_) => "绑定 UE 5.6 引擎",
            Self::BindUproject(_) => "绑定虚幻工程",
            Self::Add(ProjectList::Assets, _) => "添加打包资源",
            Self::Add(ProjectList::Files, _) => "导入素材",
            Self::Remove(ProjectList::Assets, _) => "移除清单资源",
            Self::Remove(ProjectList::Files, _) => "将素材移入回收站",
            Self::Build => "烘焙与容器校验",
        }
    }

    fn run(
        self,
        project: Option<Arc<WorkbenchProject>>,
        game: Arc<modstudio_core::config::GameRules>,
        mut progress: impl FnMut(&str),
    ) -> anyhow::Result<(Arc<WorkbenchProject>, String)> {
        let label = self.label();
        let current = || project.ok_or_else(|| anyhow::anyhow!("请先打开模组项目。"));
        let next = match self {
            Self::Create(path) => Arc::new(create_project(&path, game)?),
            Self::Open(path) => Arc::new(open_project(&path, game)?),
            Self::Build => {
                let project = current()?;
                let dir = build_project(&project, &mut progress)?;
                return Ok((
                    project,
                    format!("构建成功并已通过容器校验：{}", dir.display()),
                ));
            }
            edit => {
                let mut project = current()?;
                let next = Arc::make_mut(&mut project);
                match edit {
                    Self::BindEngine(path) => bind_engine(next, &path)?,
                    Self::BindUproject(path) => bind_uproject(next, &path)?,
                    Self::Add(ProjectList::Assets, paths) => add_project_assets(next, &paths)?,
                    Self::Add(ProjectList::Files, paths) => import_project_files(next, &paths)?,
                    Self::Remove(ProjectList::Assets, name) => remove_project_asset(next, &name)?,
                    Self::Remove(ProjectList::Files, name) => trash_project_file(next, &name)?,
                    _ => unreachable!(),
                }
                project
            }
        };
        Ok((next, format!("{label}成功。")))
    }
}

impl WorkbenchPage {
    pub(crate) fn project_busy(&self) -> bool {
        self.projects.activity.is_some()
    }

    fn run_project_action(&mut self, action: ProjectAction, cx: &mut Context<Self>) {
        if self.projects.activity.is_some() {
            return;
        }
        let project = self.projects.project.clone();
        let label = action.label();
        let opening = matches!(action, ProjectAction::Create(_) | ProjectAction::Open(_));
        self.projects.activity = Some(if matches!(action, ProjectAction::Build) {
            Activity::Building
        } else {
            Activity::Editing
        });
        let notice = format!("正在{label}……");
        AppLogger::global().info(&notice);
        self.projects.notice = Some(notice);
        cx.notify();

        let (tx, mut rx) = mpsc::unbounded_channel();
        let game = Session::config(cx).game.clone();
        let job = Session::runtime(cx).spawn_blocking(move || {
            action.run(project, game, |message| {
                AppLogger::global().info(message);
                let _ = tx.send(message.to_owned());
            })
        });
        cx.spawn(async move |page, cx| {
            while let Some(message) = rx.recv().await {
                let _ = page.update(cx, |page, cx| {
                    page.projects.notice = Some(message);
                    if page.visible && page.tab == super::WorkbenchSubTab::Projects {
                        cx.notify();
                    }
                });
            }
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let notice = match &result {
                Ok((_, message)) => {
                    AppLogger::global().info(message);
                    message.clone()
                }
                Err(error) => {
                    let message = format!("{label}失败：{error:#}");
                    AppLogger::global().error(&message);
                    message
                }
            };
            let _ = page.update(cx, |page, cx| {
                page.projects.activity = None;
                page.projects.notice = Some(notice);
                if let Ok((project, _)) = result {
                    if opening {
                        page.projects.asset_scroll = Default::default();
                        page.projects.file_scroll = Default::default();
                    }
                    page.projects.project = Some(project);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_project_folder(
        &self,
        title: &'static str,
        action: fn(PathBuf) -> ProjectAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title(title);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            move |page, handle, _, cx| {
                page.run_project_action(action(handle.into()), cx);
            },
        );
    }

    fn pick_uproject(&self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择虚幻工程文件（.uproject）")
            .add_filter("虚幻工程", &["uproject"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_file(),
            |page, handle, _, cx| {
                page.run_project_action(ProjectAction::BindUproject(handle.into()), cx);
            },
        );
    }

    fn add_to_project(&self, list: ProjectList, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = &self.projects.project else {
            return;
        };
        let dialog = rfd::AsyncFileDialog::new().set_parent(window);
        let dialog = match list {
            ProjectList::Assets => {
                let dialog = dialog
                    .set_title("添加工程 Content 内要打包的资源")
                    .add_filter("虚幻资源", &["uasset", "umap"]);
                if let Some(parent) = std::path::Path::new(&project.uproject).parent() {
                    dialog.set_directory(parent.join("Content"))
                } else {
                    dialog
                }
            }
            ProjectList::Files => dialog.set_title("选择要导入项目 Files 目录的素材"),
        };
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_files(),
            move |page, handles, _, cx| {
                if !handles.is_empty() {
                    page.run_project_action(
                        ProjectAction::Add(list, handles.into_iter().map(PathBuf::from).collect()),
                        cx,
                    );
                }
            },
        );
    }
}

fn render_project_list(
    list: ProjectList,
    project: &WorkbenchProject,
    state: &ProjectsViewState,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let busy = state.activity.is_some();
    let (id, title, count, add, remove, empty, scroll) = match list {
        ProjectList::Assets => (
            "wb-proj-assets-scroll",
            "待烘焙资源",
            project.assets.len(),
            "添加资源",
            "移除",
            "还没有待烘焙的资源。",
            &state.asset_scroll,
        ),
        ProjectList::Files => (
            "wb-proj-files-scroll",
            "Files 素材库",
            project.files.len(),
            "导入素材",
            "移入回收站",
            "Files 素材目录为空。",
            &state.file_scroll,
        ),
    };
    let add_id = match list {
        ProjectList::Assets => "wb-add-assets",
        ProjectList::Files => "wb-import-files",
    };
    let mut panel = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .p_3()
        .rounded(d.panel_radius)
        .bg(colors.surface_translucent)
        .border(d.border)
        .border_color(colors.rule)
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_weight(ty.semibold)
                        .child(format!("{title}（{count} 项）")),
                )
                .child(
                    Button::new(add_id)
                        .disabled(busy)
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Small)
                        .label(add)
                        .on_click(cx.listener(move |page, _, window, cx| {
                            page.add_to_project(list, window, cx)
                        })),
                ),
        );
    if count == 0 {
        panel = panel.child(div().text_xs().text_color(colors.text_muted).child(empty));
    } else {
        let rows = gpui::uniform_list(
            id,
            count,
            cx.processor(move |page, range: std::ops::Range<usize>, _, cx| {
                let Some(project) = &page.projects.project else {
                    return Vec::new();
                };
                let (items, prefix) = match list {
                    ProjectList::Assets => (&project.assets, "wb-rem-asset"),
                    ProjectList::Files => (&project.files, "wb-trash-file"),
                };
                range
                    .filter_map(|idx| {
                        let name = items.get(idx)?.clone();
                        Some(
                            div()
                                .debug_selector(move || format!("{prefix}-{idx}"))
                                .h(px(40.))
                                .w_full()
                                .py_1()
                                .child(
                                    div()
                                        .size_full()
                                        .rounded(d.badge_radius)
                                        .bg(colors.canvas)
                                        .flex()
                                        .items_center()
                                        .px_2()
                                        .gap_2()
                                        .text_xs()
                                        .child(
                                            div().truncate().flex_1().min_w_0().child(name.clone()),
                                        )
                                        .child(
                                            Button::new((prefix, idx))
                                                .disabled(busy)
                                                .size(ButtonSize::Small)
                                                .label(remove)
                                                .on_click(cx.listener(move |page, _, _, cx| {
                                                    page.run_project_action(
                                                        ProjectAction::Remove(list, name.clone()),
                                                        cx,
                                                    );
                                                })),
                                        ),
                                ),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(scroll)
        .size_full();
        panel = panel.child(div().flex_1().min_h_0().child(rows));
    }
    panel
}

pub fn render_projects_toolbar(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let d = theme.dimensions;
    let st = &app.projects;
    let busy = st.activity.is_some();
    let building = matches!(st.activity, Some(Activity::Building));
    let has_project = st.project.is_some();
    let btn_open = Button::new("wb-proj-open")
        .label("打开项目")
        .icon("icons/folder-open.svg")
        .disabled(busy)
        .on_click(cx.listener(|this, _, window, cx| {
            this.pick_project_folder("打开已有模组项目目录", ProjectAction::Open, window, cx)
        }));
    let btn_new = Button::new("wb-proj-new")
        .label("新建项目")
        .disabled(busy)
        .variant(ButtonVariant::Primary)
        .on_click(cx.listener(|this, _, window, cx| {
            this.pick_project_folder("为新模组项目选择空目录", ProjectAction::Create, window, cx)
        }));
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(d.gap);
    if has_project {
        row = row
            .child(
                Button::new("wb-proj-engine")
                    .disabled(busy)
                    .size(ButtonSize::Small)
                    .label("绑定 UE 5.6")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.pick_project_folder(
                            "选择 UE 5.6 引擎安装目录",
                            ProjectAction::BindEngine,
                            window,
                            cx,
                        )
                    })),
            )
            .child(
                Button::new("wb-proj-uproj")
                    .disabled(busy)
                    .size(ButtonSize::Small)
                    .label("绑定 .uproject")
                    .on_click(cx.listener(|this, _, window, cx| this.pick_uproject(window, cx))),
            )
            .child(
                Button::new("wb-proj-build")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Small)
                    .label("烘焙并校验容器")
                    .loading(building)
                    .disabled(busy || !Session::config(cx).game.supports_packages())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_project_action(ProjectAction::Build, cx)
                    })),
            );
    }

    row.child(btn_open).child(btn_new)
}

pub fn render_projects_view(
    app: &WorkbenchPage,
    cx: &mut Context<WorkbenchPage>,
) -> impl IntoElement + use<> {
    let theme = ThemeManager::current(cx);
    let ty = theme.typography;
    let d = theme.dimensions;
    let colors = theme.colors;
    let st = &app.projects;
    let mut root = div().flex().flex_col().size_full().gap(d.block_gap);

    let busy = st.activity.is_some();
    if let Some(notice) = st.notice.clone() {
        root = root.child(
            InlineNotice::new("project-notice", notice).when(busy && app.visible, |item| {
                item.activity_icon("icons/loader-circle.svg")
            }),
        );
    }

    let Some(project) = &st.project else {
        return root.child(
            div()
                .w_full()
                .h(px(280.0))
                .rounded(d.panel_radius)
                .bg(colors.surface)
                .border(d.border)
                .border_color(colors.rule)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(d.block_gap)
                .p(px(24.0))
                .child(svg_icon("icons/folder.svg", 32.0, colors.text_muted))
                .child(
                    div()
                        .text_size(ty.section_heading)
                        .font_weight(ty.bold)
                        .text_color(colors.text)
                        .child("尚未打开模组项目"),
                )
                .child(
                    div()
                        .text_size(ty.caption)
                        .text_color(colors.text_muted)
                        .child("新建或打开模组目录，关联虚幻工程后即可选择资源、烘焙并打包。"),
                ),
        );
    };

    let open_proj_dir = project.directory.clone();
    let open_builds_dir = project.directory.join("Builds");
    let open_proj_btn = Button::new("wb-open-proj-dir")
        .size(ButtonSize::Small)
        .label("打开项目目录")
        .on_click(move |_, _, _| {
            crate::open_path_detached(open_proj_dir.clone());
        });
    let open_builds_btn = Button::new("wb-open-builds-dir")
        .size(ButtonSize::Small)
        .label("打开 Builds")
        .on_click(move |_, _, cx| {
            let directory = open_builds_dir.clone();
            cx.background_executor()
                .spawn(async move {
                    match std::fs::create_dir_all(&directory) {
                        Ok(()) => crate::open_path_detached(directory),
                        Err(error) => {
                            AppLogger::global().error(format!("创建构建目录失败：{error}"))
                        }
                    }
                })
                .detach();
        });

    root.child(
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .p_3()
                    .rounded(d.panel_radius)
                    .bg(colors.surface_translucent)
                    .border(d.border)
                    .border_color(colors.rule)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .text_xs()
                            .child(
                                div()
                                    .truncate()
                                    .child(format!("项目目录：{}", project.directory.display())),
                            )
                            .child(div().truncate().child(format!(
                                "UE 5.6 引擎：{}",
                                if project.engine.is_empty() {
                                    "未绑定"
                                } else {
                                    &project.engine
                                }
                            )))
                            .child(div().truncate().child(format!(
                                "虚幻工程：{}",
                                if project.uproject.is_empty() {
                                    "未绑定"
                                } else {
                                    &project.uproject
                                }
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(open_proj_btn)
                            .child(open_builds_btn),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .child(render_project_list(ProjectList::Assets, project, st, cx))
                    .child(render_project_list(ProjectList::Files, project, st, cx)),
            ),
    )
}

#[cfg(test)]
#[path = "../../tests/features/workbench/projects.rs"]
mod tests;
