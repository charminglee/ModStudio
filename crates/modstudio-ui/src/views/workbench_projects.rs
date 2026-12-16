//! 工作台 UE 5.6 模组项目视图：项目创建／打开、引擎与工程绑定、资产清单、Files 素材库回收站与异步烘焙校验。

use crate::app::Session;
use crate::motion::InteractionHost as _;
use std::path::PathBuf;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use modstudio_workbench::projects::{
    WorkbenchProject, add_project_assets, bind_engine, bind_uproject, build_project,
    create_project, import_project_files, open_project, remove_project_asset, trash_project_file,
};
use tokio::sync::mpsc;

use crate::assets::{spinning_loader_icon, svg_icon};
use crate::{ModStudioApp, theme};

#[derive(Default)]
pub struct ProjectsViewState {
    pub project: Option<WorkbenchProject>,
    pub building: bool,
    pub notice: Option<String>,
}

impl ModStudioApp {
    pub(crate) fn wb_create_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("为新模组项目选择空目录");
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            |this, handle, _, cx| {
                let dir = PathBuf::from(handle);
                match create_project(&dir) {
                    Ok(proj) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice = Some("已新建模组项目。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("新建项目失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_open_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("打开已有模组项目目录");
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            |this, handle, _, cx| {
                let dir = PathBuf::from(handle);
                match open_project(&dir) {
                    Ok(proj) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice = Some("已打开模组项目。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("打开项目失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_bind_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.projects.project.is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择 UE 5.6 引擎安装目录");
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_folder(),
            |this, handle, _, cx| {
                let Some(mut proj) = this.workbench.projects.project.clone() else {
                    return;
                };
                let dir = PathBuf::from(handle);
                match bind_engine(&mut proj, &dir) {
                    Ok(()) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice =
                            Some("已成功绑定 UE 5.6 引擎目录。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("绑定引擎失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_bind_uproject(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.projects.project.is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择虚幻工程文件（.uproject）")
            .add_filter("虚幻工程", &["uproject"]);
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_file(),
            |this, handle, _, cx| {
                let Some(mut proj) = this.workbench.projects.project.clone() else {
                    return;
                };
                let file = PathBuf::from(handle);
                match bind_uproject(&mut proj, &file) {
                    Ok(()) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice = Some("已成功绑定虚幻工程。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("绑定工程失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_add_project_assets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(proj) = self.workbench.projects.project.as_ref() else {
            return;
        };
        let mut dlg = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("添加工程 Content 内要打包的资源")
            .add_filter("虚幻资源", &["uasset", "umap"]);
        if !proj.uproject.is_empty()
            && let Some(parent) = PathBuf::from(&proj.uproject).parent()
        {
            let content = parent.join("Content");
            if content.is_dir() {
                dlg = dlg.set_directory(content);
            }
        }
        Session::run_file_dialog(
            window,
            cx,
            || dlg.pick_files(),
            |this, handles, _, cx| {
                let Some(mut proj) = this.workbench.projects.project.clone() else {
                    return;
                };
                let files: Vec<PathBuf> = handles.into_iter().map(PathBuf::from).collect();
                match add_project_assets(&mut proj, &files) {
                    Ok(()) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice = Some("已添加资源到打包清单。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("添加资源失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_import_project_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workbench.projects.project.is_none() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .set_title("选择要导入项目 Files 目录的素材");
        Session::run_file_dialog(
            window,
            cx,
            || dialog.pick_files(),
            |this, handles, _, cx| {
                let Some(mut proj) = this.workbench.projects.project.clone() else {
                    return;
                };
                let files: Vec<PathBuf> = handles.into_iter().map(PathBuf::from).collect();
                match import_project_files(&mut proj, &files) {
                    Ok(()) => {
                        this.workbench.projects.project = Some(proj);
                        this.workbench.projects.notice =
                            Some("已导入素材到 Files 目录。".to_string());
                    }
                    Err(error) => {
                        this.workbench.projects.notice = Some(format!("导入素材失败：{error:#}"));
                    }
                }
                cx.notify();
            },
        );
    }

    pub(crate) fn wb_build_project(&mut self, cx: &mut Context<Self>) {
        if self.workbench.projects.building {
            return;
        }
        let Some(proj) = self.workbench.projects.project.clone() else {
            return;
        };
        self.workbench.projects.building = true;
        self.workbench.projects.notice = Some("正在启动 UE 5.6 烘焙与容器校验……".to_string());
        cx.notify();

        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = Session::runtime(cx).spawn_blocking(move || {
            build_project(&proj, |msg| {
                let _ = tx.send(msg.to_owned());
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(message) = rx.recv().await {
                if this
                    .update(cx, |view, cx| {
                        view.workbench.projects.notice = Some(message);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                view.workbench.projects.building = false;
                view.workbench.projects.notice = Some(match result {
                    Ok(Ok(dir)) => format!("构建成功并已通过容器校验：{}", dir.display()),
                    Ok(Err(error)) => format!("构建失败：{error:#}"),
                    Err(error) => format!("构建任务异常：{error}"),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

/// 工作台标题栏右侧内嵌的模组项目工具栏（严格对齐原版 `step_15_shot_1.png`）。
pub fn render_projects_toolbar(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.projects;
    let building = st.building;
    let has_project = st.project.is_some();
    let reduced = app.reduced_motion;

    let open_s = app.interaction_sample("wb-proj-open");
    let btn_open = div()
        .id("wb-proj-open")
        .relative()
        .h(px(36.0))
        .px(px(14.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-proj-open"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-proj-open"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-proj-open"),
        )
        .on_click(cx.listener(|this, _, window, cx| this.wb_open_project(window, cx)))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(open_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::cream(),
                    theme::sand_pill(),
                    open_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::border_control()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(7.0))
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::ink())
                .child(svg_icon("icons/folder-open.svg", 15.0, theme::ink()))
                .child("打开项目"),
        );

    let new_s = app.interaction_sample("wb-proj-new");
    let btn_new = div()
        .id("wb-proj-new")
        .relative()
        .h(px(36.0))
        .px(px(16.0))
        .cursor_pointer()
        .on_hover(ModStudioApp::bind_hover(cx, "wb-proj-new"))
        .on_mouse_down(
            MouseButton::Left,
            ModStudioApp::bind_press_down(cx, "wb-proj-new"),
        )
        .on_mouse_up(
            MouseButton::Left,
            ModStudioApp::bind_press_up(cx, "wb-proj-new"),
        )
        .on_click(cx.listener(|this, _, window, cx| this.wb_create_project(window, cx)))
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .inset(px(new_s.press_inset(reduced)))
                .rounded(px(6.0))
                .bg(theme::lerp_hsla(
                    theme::vermilion(),
                    theme::vermilion_hover(),
                    new_s.hover_fast,
                ))
                .border_1()
                .border_color(theme::vermilion()),
        )
        .child(
            div()
                .relative()
                .text_size(px(14.0))
                .font_semibold()
                .text_color(theme::cream())
                .child("新建项目"),
        );

    let mut row = div().flex().items_center().gap(px(8.0));

    if has_project {
        row = row
            .child(
                Button::new("wb-proj-engine")
                    .secondary()
                    .small()
                    .label("绑定 UE 5.6")
                    .on_click(cx.listener(|this, _, window, cx| this.wb_bind_engine(window, cx))),
            )
            .child(
                Button::new("wb-proj-uproj")
                    .secondary()
                    .small()
                    .label("绑定 .uproject")
                    .on_click(cx.listener(|this, _, window, cx| this.wb_bind_uproject(window, cx))),
            )
            .child(
                Button::new("wb-proj-build")
                    .primary()
                    .small()
                    .label(if building {
                        "烘焙构建中……"
                    } else {
                        "烘焙并校验容器"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.wb_build_project(cx))),
            );
    }

    row.child(btn_open).child(btn_new)
}

pub fn render_projects_view(
    app: &ModStudioApp,
    cx: &mut Context<ModStudioApp>,
) -> impl IntoElement + use<> {
    let st = &app.workbench.projects;
    let mut root = div().flex().flex_col().size_full().gap(px(12.0));

    if let Some(notice) = st.notice.clone() {
        let building = st.building;
        root = root.child(
            div()
                .px(px(14.0))
                .py(px(8.0))
                .rounded(px(6.0))
                .bg(theme::peach())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(theme::ink())
                .when(building, |el| {
                    el.child(spinning_loader_icon(
                        14.0,
                        theme::vermilion(),
                        !app.reduced_motion,
                    ))
                })
                .child(notice),
        );
    }

    let Some(project) = &st.project else {
        return root.child(
            div()
                .w_full()
                .h(px(280.0))
                .rounded(px(8.0))
                .bg(theme::cream())
                .border_1()
                .border_color(theme::rule())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .p(px(24.0))
                .child(svg_icon("icons/folder.svg", 32.0, theme::muted_ink()))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_bold()
                        .text_color(theme::ink())
                        .child("尚未打开模组项目"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::muted_ink())
                        .child("新建或打开模组目录，关联虚幻工程后即可选择资源、烘焙并打包。"),
                ),
        );
    };

    let open_proj_dir = project.directory.clone();
    let open_builds_dir = project.directory.join("Builds");
    let open_proj_btn = Button::new("wb-open-proj-dir")
        .secondary()
        .xsmall()
        .label("打开项目目录")
        .on_click(move |_, _, _| {
            crate::open_path_detached(open_proj_dir.clone());
        });
    let open_builds_btn = Button::new("wb-open-builds-dir")
        .secondary()
        .xsmall()
        .label("打开 Builds")
        .on_click(move |_, _, _| {
            let _ = std::fs::create_dir_all(&open_builds_dir);
            crate::open_path_detached(open_builds_dir.clone());
        });

    let add_asset_btn = Button::new("wb-add-assets")
        .primary()
        .xsmall()
        .label("添加资源")
        .on_click(cx.listener(|this, _, window, cx| this.wb_add_project_assets(window, cx)));

    let mut assets_list = div()
        .id("wb-proj-assets-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();
    if project.assets.is_empty() {
        assets_list = assets_list.child(
            div()
                .text_xs()
                .text_color(theme::muted_ink())
                .child("尚未添加待烘焙的 .uasset ／ .umap 资源。"),
        );
    } else {
        for (idx, asset) in project.assets.iter().enumerate() {
            let a_rem = asset.clone();
            assets_list = assets_list.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(theme::paper())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .child(div().truncate().flex_1().child(asset.clone()))
                    .child(
                        Button::new(("wb-rem-asset", idx))
                            .secondary()
                            .xsmall()
                            .label("移除")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(mut proj) = this.workbench.projects.project.clone()
                                    && remove_project_asset(&mut proj, &a_rem).is_ok()
                                {
                                    this.workbench.projects.project = Some(proj);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
    }

    let import_files_btn = Button::new("wb-import-files")
        .primary()
        .xsmall()
        .label("导入素材")
        .on_click(cx.listener(|this, _, window, cx| this.wb_import_project_files(window, cx)));

    let mut files_list = div()
        .id("wb-proj-files-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_1();
    if project.files.is_empty() {
        files_list = files_list.child(
            div()
                .text_xs()
                .text_color(theme::muted_ink())
                .child("Files 素材目录为空。"),
        );
    } else {
        for (idx, file) in project.files.iter().enumerate() {
            let f_trash = file.clone();
            files_list = files_list.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(theme::paper())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .child(div().truncate().flex_1().child(file.clone()))
                    .child(
                        Button::new(("wb-trash-file", idx))
                            .secondary()
                            .xsmall()
                            .label("移入回收站")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(mut proj) = this.workbench.projects.project.clone() {
                                    match trash_project_file(&mut proj, &f_trash) {
                                        Ok(()) => {
                                            this.workbench.projects.project = Some(proj);
                                            this.workbench.projects.notice =
                                                Some(format!("已将「{f_trash}」移入回收站。"));
                                        }
                                        Err(error) => {
                                            this.workbench.projects.notice =
                                                Some(format!("移入回收站失败：{error:#}"));
                                        }
                                    }
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
    }

    root.child(
        div()
            .flex_1()
            .min_h_0()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(theme::surface_cream())
                    .border_1()
                    .border_color(theme::rule())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_xs()
                            .child(format!("项目目录：{}", project.directory.display()))
                            .child(format!(
                                "UE 5.6 引擎：{}",
                                if project.engine.is_empty() {
                                    "未绑定"
                                } else {
                                    &project.engine
                                }
                            ))
                            .child(format!(
                                "虚幻工程：{}",
                                if project.uproject.is_empty() {
                                    "未绑定"
                                } else {
                                    &project.uproject
                                }
                            )),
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
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .p_3()
                            .rounded(px(8.0))
                            .bg(theme::surface_cream())
                            .border_1()
                            .border_color(theme::rule())
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_xs().font_semibold().child(format!(
                                        "待烘焙打包资产（{} 项）",
                                        project.assets.len()
                                    )))
                                    .child(add_asset_btn),
                            )
                            .child(assets_list),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .p_3()
                            .rounded(px(8.0))
                            .bg(theme::surface_cream())
                            .border_1()
                            .border_color(theme::rule())
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_xs().font_semibold().child(format!(
                                        "Files 素材库（{} 项）",
                                        project.files.len()
                                    )))
                                    .child(import_files_btn),
                            )
                            .child(files_list),
                    ),
            ),
    )
}
