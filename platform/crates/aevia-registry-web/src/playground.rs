//! The interactive Rust-Playground-style Aevia playground (`/playground`).
//!
//! All interactivity (live syntax highlighting, line numbers, `Tab`
//! indentation, `Ctrl/Cmd+Enter` execution, `#code=` base64url sharing, and
//! `.aev` download) is driven by `APP_JS` through `data-*` attributes so the
//! page complies with the strict `script-src 'self'; style-src 'self'` CSP.

use aevia_registry_core::Lang;
use aevia_registry_core::vm::Viewer;
use leptos::prelude::AnyView;
use leptos::prelude::IntoAny;
use leptos::prelude::*;

use crate::Msg;
use crate::layout;

const TITLE: Msg = Msg::new("playground", "在线演练场");
const LEDE: Msg = Msg::new(
    "Write, type-check, test, format, and run Aevia code in an isolated sandbox.",
    "在隔离沙箱中编写、类型检查、测试、格式化并运行 Aevia 代码。",
);
const OFFLINE_NOTICE: Msg = Msg::new(
    "Execution worker is offline (AEVIA_PLAYGROUND_URL is not configured). You can still edit, switch examples, share URLs, copy, and download .aev files.",
    "执行服务当前离线（未配置 AEVIA_PLAYGROUND_URL）。你仍可编辑代码、切换示例、生成分享链接、复制或下载 .aev 文件。",
);

const RUN_LABEL: Msg = Msg::new("Run (Ctrl+Enter)", "运行 (Ctrl+Enter)");
const CHECK_LABEL: Msg = Msg::new("Check", "检查");
const TEST_LABEL: Msg = Msg::new("Test", "测试");
const FORMAT_LABEL: Msg = Msg::new("Format", "格式化");
const EXAMPLES_LABEL: Msg = Msg::new("Examples", "示例");
const SHARE_LABEL: Msg = Msg::new("Share", "分享");
const COPY_LABEL: Msg = Msg::new("Copy", "复制");
const RESET_LABEL: Msg = Msg::new("Reset", "重置");
const DOWNLOAD_LABEL: Msg = Msg::new("Download .aev", "下载 .aev");

const EDITOR_LABEL: Msg = Msg::new("Aevia source code editor", "Aevia 源代码编辑器");
const OUTPUT_TITLE: Msg = Msg::new("Output", "输出");
const STATUS_READY: Msg = Msg::new("Ready", "就绪");
const STATUS_RUNNING: Msg = Msg::new("Running…", "正在运行…");
const STATUS_OK: Msg = Msg::new("OK", "成功");
const STATUS_ERROR: Msg = Msg::new("Error", "错误");
const STATUS_TIMEOUT: Msg = Msg::new("Timeout", "超时");
const STATUS_LIMIT: Msg = Msg::new("Output limit", "输出超限");
const STATUS_OFFLINE: Msg = Msg::new("Offline", "离线");
const EMPTY_OUTPUT: Msg = Msg::new(
    "Press Run (Ctrl+Enter) to execute the program.",
    "按“运行”(Ctrl+Enter) 执行程序。",
);
const MSG_COPIED: Msg = Msg::new("Copied!", "已复制！");
const MSG_SHARED: Msg = Msg::new("Link copied!", "链接已复制！");
const MSG_BUSY: Msg = Msg::new(
    "The runner is busy. Try again shortly.",
    "运行服务繁忙，请稍后重试。",
);
const MSG_INPUT: Msg = Msg::new(
    "Enter up to 16 KiB of non-empty Aevia source.",
    "请输入不超过 16 KiB 的非空 Aevia 源代码。",
);
const MSG_UNAVAILABLE: Msg = Msg::new(
    "The execution worker is unavailable.",
    "执行服务暂不可用。",
);
const MSG_NO_OUTPUT: Msg = Msg::new(
    "Completed with no output.",
    "运行完成，无输出。",
);

struct Example {
    id: &'static str,
    label: Msg,
    code: &'static str,
}

const EXAMPLES: [Example; 6] = [
    Example {
        id: "hello_units",
        label: Msg::new("Hello & Units", "入门与量纲"),
        code: r#"let g_earth = 9.80665 m/s^2

## Free-fall time from height `h` under standard gravity `g_earth`.
fn fall_time(h: Float[Length]): Float[Time] =
    sqrt(2.0 * h / g_earth)

test "free-fall time from 4.9 m is about 1 s" =
    abs(fall_time(4.903325 m) - 1.0 s) < 1e-6 s

fn main(): IO Unit = do
    let h = 3.2 m
    let t = fall_time(h)
    println("fall_time(3.2 m) = {t}")
"#,
    },
    Example {
        id: "dimensional_safety",
        label: Msg::new("Dimensional Safety", "量纲安全检查"),
        code: r#"## Kinetic energy E = 1/2 m v^2 has dimension [Mass * Length^2 / Time^2].
fn kinetic_energy(mass: Float[Mass], speed: Float[Length / Time]): Float[Mass * Length^2 / Time^2] =
    0.5 * mass * speed^2

fn main(): IO Unit = do
    let e = kinetic_energy(2.0 kg, 5.0 m/s)
    println("E = {e}")
    let delta_t = 25.0 °C - 18.0 °C
    println("delta_T = {delta_t}")
    ## Uncommenting the line below fails at compile time:
    ## let bad = 2.0 kg + 5.0 m
"#,
    },
    Example {
        id: "ode_physics",
        label: Msg::new("Quadrature & Physics", "数值积分与物理"),
        code: r#"## Velocity profile v(t) = a * t under constant acceleration.
fn velocity(t: Float[Time]): Float[Length / Time] =
    (2.0 m/s^2) * t

test "numerical integral matches analytical distance" =
    match quadrature(velocity, 0.0 s, 4.0 s) with
    | Ok(dist) -> abs(dist - 16.0 m) < 1e-9 m
    | Err(_) -> false

fn main(): IO Unit = do
    println(quadrature(velocity, 0.0 s, 4.0 s))
"#,
    },
    Example {
        id: "matrix_linalg",
        label: Msg::new("Matrix & Linear Algebra", "矩阵与线性代数"),
        code: r#"fn predict(weights: Tensor<[2,2], Float>, inputs: Tensor<[2], Float[Length]>): Tensor<[2], Float[Length]> =
    weights @ inputs

fn main(): IO Unit = do
    let weights = [[0.75, 0.25], [0.4, 0.6]]
    let values = predict(weights, [2.0 m, 6.0 m])
    println(shape(values))
    println(values)
    let a = [[3.0, 1.0], [1.0, 2.0]]
    let b = [9.0, 8.0]
    println("linsolve = {linsolve(a, b)}")
"#,
    },
    Example {
        id: "symbolic_calculus",
        label: Msg::new("Symbolic Calculus", "符号微积分"),
        code: r#"fn potential(x: Real[Length]): Real[Mass * Length^2 / Time^2] =
    (2 kg / 1 s^2) * x^2 / 2

test "exact symbolic kinetic energy simplifies" =
    approx(potential(3 m)) == Ok(9.0 J)

fn main(): IO Unit = do
    let force_mag = diff(potential)
    println(potential(3 m))
    println(force_mag(3 m))
    println(approx(force_mag(3 m)))
"#,
    },
    Example {
        id: "error_handling",
        label: Msg::new("Error Handling", "错误处理"),
        code: r#"fn parse_positive(text: String): Result<Float[Length], String> =
    match parse_float(text) with
    | Err(_) -> Err("expected a number, got: {text}")
    | Ok(v) ->
        if v > 0.0 then Ok(v * 1.0 m)
        else Err("length must be positive")

fn compute_speed(dist_text: String, time_text: String): Result<Float[Length / Time], String> =
    let d = parse_positive(dist_text)?
    let t = match parse_float(time_text) with
        | Err(_) -> Err("invalid time")?
        | Ok(v) -> if v > 0.0 then v * 1.0 s else Err("time must be positive")?
    Ok(d / t)

test "valid inputs produce speed" =
    compute_speed("10.0", "2.0") == Ok(5.0 m/s)

fn main(): IO Unit = do
    println(compute_speed("100.0", "12.5"))
    println(compute_speed("-5.0", "2.0"))
"#,
    },
];

/// Renders `/playground`.
#[must_use]
pub fn playground_page(
    lang: Lang,
    runner_enabled: bool,
    viewer: Option<&Viewer>,
) -> String {
    let default_code = EXAMPLES[0].code;
    let offline_banner = (!runner_enabled).then(|| {
        view! {
            <p class="notice-warn" role="status">{OFFLINE_NOTICE.of(lang)}</p>
        }
    });
    let example_options: Vec<AnyView> = EXAMPLES
        .iter()
        .map(|ex| {
            view! {
                <option value=ex.id data-code=ex.code>{ex.label.of(lang)}</option>
            }
            .into_any()
        })
        .collect();

    layout::page(
        lang,
        TITLE.of(lang),
        "/playground",
        viewer,
        view! {
            <section class="page-head pg-head">
                <h1>{TITLE.of(lang)}</h1>
                <p>{LEDE.of(lang)}</p>
            </section>
            {offline_banner}
            <div
                id="pg-root"
                class="pg-shell"
                data-endpoint="/api/v1/playground/run"
                data-enabled=if runner_enabled { "true" } else { "false" }
                data-status-ready=STATUS_READY.of(lang)
                data-status-running=STATUS_RUNNING.of(lang)
                data-status-ok=STATUS_OK.of(lang)
                data-status-error=STATUS_ERROR.of(lang)
                data-status-timeout=STATUS_TIMEOUT.of(lang)
                data-status-limit=STATUS_LIMIT.of(lang)
                data-status-offline=STATUS_OFFLINE.of(lang)
                data-msg-copied=MSG_COPIED.of(lang)
                data-msg-shared=MSG_SHARED.of(lang)
                data-msg-busy=MSG_BUSY.of(lang)
                data-msg-input=MSG_INPUT.of(lang)
                data-msg-unavailable=MSG_UNAVAILABLE.of(lang)
                data-msg-empty=MSG_NO_OUTPUT.of(lang)
            >
                <div class="pg-toolbar" role="toolbar" aria-label=TITLE.of(lang)>
                    <div class="pg-toolbar-group">
                        <button
                            type="button"
                            id="pg-run"
                            class="btn"
                            data-pg-mode="run"
                            disabled=!runner_enabled
                        >
                            {RUN_LABEL.of(lang)}
                        </button>
                        <button
                            type="button"
                            class="btn btn-ghost"
                            data-pg-mode="check"
                            disabled=!runner_enabled
                        >
                            {CHECK_LABEL.of(lang)}
                        </button>
                        <button
                            type="button"
                            class="btn btn-ghost"
                            data-pg-mode="test"
                            disabled=!runner_enabled
                        >
                            {TEST_LABEL.of(lang)}
                        </button>
                        <button
                            type="button"
                            class="btn btn-ghost"
                            data-pg-mode="format"
                            disabled=!runner_enabled
                        >
                            {FORMAT_LABEL.of(lang)}
                        </button>
                    </div>
                    <div class="pg-toolbar-group pg-toolbar-right">
                        <label class="pg-select-label">
                            <span class="sr-only">{EXAMPLES_LABEL.of(lang)}</span>
                            <select id="pg-examples" aria-label=EXAMPLES_LABEL.of(lang)>
                                {example_options}
                            </select>
                        </label>
                        <button type="button" id="pg-share" class="btn btn-ghost">
                            {SHARE_LABEL.of(lang)}
                        </button>
                        <button type="button" id="pg-copy" class="btn btn-ghost">
                            {COPY_LABEL.of(lang)}
                        </button>
                        <button type="button" id="pg-reset" class="btn btn-ghost">
                            {RESET_LABEL.of(lang)}
                        </button>
                        <button type="button" id="pg-download" class="btn btn-ghost">
                            {DOWNLOAD_LABEL.of(lang)}
                        </button>
                    </div>
                </div>
                <div class="pg-workspace">
                    <div class="pg-editor-pane">
                        <div class="pg-gutter" id="pg-gutter" aria-hidden="true">"1"</div>
                        <div class="pg-editor-wrap">
                            <pre class="pg-highlight" aria-hidden="true">
                                <code class="language-aevia" id="pg-highlight">{default_code}</code>
                            </pre>
                            <textarea
                                id="pg-editor"
                                class="pg-textarea"
                                spellcheck="false"
                                autocomplete="off"
                                autocapitalize="off"
                                aria-label=EDITOR_LABEL.of(lang)
                            >{default_code}</textarea>
                        </div>
                    </div>
                    <div class="pg-output-pane">
                        <div class="pg-output-head">
                            <h2>{OUTPUT_TITLE.of(lang)}</h2>
                            <div class="pg-output-meta">
                                <span id="pg-status" class="badge badge-quiet">
                                    {if runner_enabled {
                                        STATUS_READY.of(lang)
                                    } else {
                                        STATUS_OFFLINE.of(lang)
                                    }}
                                </span>
                                <span id="pg-duration" class="mono muted small"></span>
                            </div>
                        </div>
                        <div class="pg-output-body" aria-live="polite">
                            <p id="pg-empty" class="muted">{EMPTY_OUTPUT.of(lang)}</p>
                            <section id="pg-stdout-wrap" class="pg-stream" hidden>
                                <h3 class="pg-stream-title">"stdout"</h3>
                                <pre id="pg-stdout"></pre>
                            </section>
                            <section id="pg-stderr-wrap" class="pg-stream pg-stream-err" hidden>
                                <h3 class="pg-stream-title">"stderr"</h3>
                                <pre id="pg-stderr"></pre>
                            </section>
                        </div>
                    </div>
                </div>
            </div>
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playground_renders_split_pane_and_examples_in_both_languages() {
        let en = playground_page(Lang::En, true, None);
        assert!(en.contains(r#"id="pg-editor""#));
        assert!(en.contains(r#"id="pg-examples""#));
        assert!(en.contains(r#"data-pg-mode="run""#));
        assert!(en.contains(r#"data-pg-mode="check""#));
        assert!(en.contains(r#"data-pg-mode="test""#));
        assert!(en.contains(r#"data-pg-mode="format""#));
        assert!(en.contains("Hello &amp; Units"));
        assert!(!en.contains("AEVIA_PLAYGROUND_URL is not configured"));

        let zh = playground_page(Lang::Zh, false, None);
        assert!(zh.contains(r#"<html lang="zh-CN">"#));
        assert!(zh.contains("在线演练场"));
        assert!(zh.contains("AEVIA_PLAYGROUND_URL"));
        assert!(zh.contains("下载 .aev"));
    }
}
