//! Sample message bodies the rich-chat fixture shows. They are synthetic
//! data, like a test's, and never reach an agent.

pub(super) const MATH: &str = r#"## Weighted estimation // i18n: data

Compare prose x + y = 12 with inline math $x + y = 12$: both should read at the same size.

For each event, the weight is $w_i = \frac{p_i}{1-p_i}$ and the yield is $N = \sum_{i=1}^{n} w_i$.

\[
\hat x_{\rm norm}
=
\frac{c_3}{1.25}
-\tanh(p_2-0.2).
\]

\[
\sigma_N = \sqrt{\sum_{i=1}^{n} w_i^2}
\]

| Region | Events | Predicted yield |
|:--|--:|--:|
| Control | 2,000 | $N_C = 134.2$ |
| Validation | 1,250 | $N_V = 82.6$ |

**The estimate uses the same weights throughout.** Inline math follows the text baseline and display equations have their own row.

```python
weights = probability / (1 - probability)
yield_estimate = weights.sum()
uncertainty = (weights ** 2).sum() ** 0.5
```
"#;
pub(super) const DIAGRAM: &str = "## How a turn runs\n\nEach prompt loops through tools until the agent can answer:\n\n```mermaid\nflowchart LR\n  A[User prompt] --> B{Needs tools?}\n  B -->|yes| C[Run tool]\n  C --> D[Read result]\n  D --> B\n  B -->|no| E[Answer]\n```\n\nThe chat and the daemon talk like this:\n\n```mermaid\nsequenceDiagram\n  participant S as Sheprd\n  participant H as herdr-acp\n  participant A as Agent\n  S->>H: prompt\n  H->>A: session/prompt\n  A-->>H: updates\n  H-->>S: transcript changes\n```\n\nAnd the crates, as Graphviz:\n\n```dot\ndigraph {\n  rankdir=LR\n  gpui -> client -> protocol\n  gpui -> diagram\n}\n```\n"; // i18n: data
pub(super) const CODE: &str = "## Code keeps its structure\n\nInline `left\tright` retains separation. The tab-indented block scrolls horizontally.\n\n```rust\nfn main() {\n\tlet α = \"a deliberately long source line that extends beyond the narrow reading column while keeping its original indentation, Unicode, and copied content intact\";\n\tprintln!(\"{α}\");\n\n\t// A blank source line keeps the same line height.\n}\n```\n\nThis indented Markdown image stays literal code:\n\n    ![example](https://example.org/plot.png)\n"; // i18n: data
pub(super) const USER: &str = "Check **four** with $x^2$, `inline code`, and a [reference](https://example.org).\n\n$$y=x+1$$\n\n```python\nprint(2 ** 2)\n```\n\n| Input | Result |\n|:--|--:|\n| 2 | 4 |"; // i18n: data
// i18n: data
pub(super) const REMOTE_TABLE: &str = r#"## Research drafts

| Paper | Draft PDF | Overleaf import |
|:--|:--|:--|
| Detector calibration | [PDF](/work/research/SmartPixels/manuscripts/detector-calibration/DetectorCalibration_Study_Draft_2026_11_02.pdf) | [ZIP](/work/research/SmartPixels/manuscripts/detector-calibration/DetectorCalibration_Overleaf_Import_2026_11_02.zip) |
| Event reconstruction | [PDF](/work/research/SmartPixels/manuscripts/event-reconstruction/EventReconstruction_Methods_Draft_2026_11_02.pdf) | [ZIP](/work/research/SmartPixels/manuscripts/event-reconstruction/EventReconstruction_Overleaf_Import_2026_11_02.zip) |
"#;
pub(super) const CONVERSATION: &str = r#"## A clearer conversation // i18n: data

Messages should be comfortable to read. Ordinary paragraphs, **important details**, and links should share the same typography, whether the answer contains an equation or just a few sentences.

### What changed

- **Readable text:** a proportional font with room between paragraphs.
- **Clear structure:** headings, lists, and code have distinct styles.
- **The same conversation:** the reply button opens your existing terminal.

You can choose a layout using the **Bubbles** button in the header. See the [feature guide](https://github.com/sheprd-labs/sheprd) for the upstream project.

> This is a synthetic preview. No agent is connected and no message will be sent.
"#;
