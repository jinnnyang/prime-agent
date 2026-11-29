---
title: "Page-backed memory"
---

分支 `feat/harness-digest-coverage` 上的记忆模型：**markdown 页是真相源，digest 里的索引是渲染产物**。本文档只描述已实现的代码，未实现的部分在 §7 单列。

## 1. 存储

```
<agent dir>/memory/
├── pages/<type>/<slug>.md     # 知识页（真相源）
├── pages/_entities/*.md       # 结构节点：真实页，但不进索引
├── archive/<slug>.md          # 归档的页（删除 = 移到这里 + 墓碑）
├── _archive.md                # 墓碑行：slug — title (archived date)
└── journal/dream.log.jsonl    # dream pass 的 journal
```

四种 type，索引按此顺序输出：`world`（与本机、仓库、版本无关的事实）、`model`（稳定偏好、规则、常规答案）、`observation`（≥2 次经验归纳，带证据）、`experience`（单次会话记录）。

**type 是衰减档位，不是出处**：证据积累，页就往上一格走（`experience → observation → model → world`）。没有降级——没人读的页只是自然衰减到归档。升级只走 `rlm.harness` / `prime-agent memory promote`，不手写 `type:`，因为移动的目标必须同时删掉旧目录里的副本（否则加载器按目录顺序挑，见 `_promote_memory_page`）。档位判据：`experience` 要 2 条独立证据；`observation` 要 2 种 `kind`；`world` 要 `web`/`file`/`cmd` 这类机器可复核的证据。`status: disputed` 的页不升级。

页的 frontmatter：`slug` / `type` / `title` / `hook`（"什么时候该读我"）/ `status` / `updated`，可选 `evidence`（列表）、`weight`（宿主统计）、`relations`、`history`。

`status: archive` / `invalidated` 不进索引；`status: disputed` 单独成段，与已定事实分开列。

## 2. digest 里的索引

有页时，digest 是 **entries 段 + memory 段**：

- entries 段：prompt / skill / subagent / factory，逻辑与本分支之前完全一致。
- memory 段：页索引（`slug — title` + `· read when:`），正文要用文件工具读（`bash` / `python_repl`）。

索引预算 1700 字符，超过后按固定阶梯降级：缩短路由行 → 去掉路由行 → 每类只列最新 4 页 + `+N more`。实测 12 页中文语料：entries 段 633 tok + memory 段 737 tok（说明 + 索引）+ 到期提示 48 tok = **1420 tok**。

## 3. 写路径

| 入口 | 行为 |
|---|---|
| `rlm.harness.create_memory(title, content, *, type=, hook=, id=)` | 写 `<type>/<slug>.md`，`type` 默认 `experience`，`status: draft`。页是**全局**的：`global_=False` 会抛 `ValueError`，不会把会话内记忆悄悄变成跨会话记忆 |
| `rlm.harness.update_memory(id, ...)` | 重写正文，**保留调用方没给的 frontmatter 字段**（`evidence` 块、`weight` 等） |
| `rlm.harness.delete_memory(id)` | 先按 §4 的规则校验，再归档 + 墓碑（不 unlink）；不合格时抛 `ValueError` 并说明原因 |
| `rlm.harness.merge_pages(keep, absorb)` | 合并两页（pass 判定同一结论后调用）：正文去重、`evidence` 与 `relations` 按 YAML 值搬过去、引用精确改指幸存页、被并页归档 |
| `rlm.harness.record_dream_pass(visited=, next_hours=, ...)` | 记一次 pass：写 journal 行（含 `next_at`），拿锁→写→放锁；间隔夹在 6h–14d |
| `prime-agent memory promote <slug> [--to <type>]` | 走同一份 Python 规则把页升一格；`--to` 只用来校验，不是授权——给的目标不是证据挣来的那格就返回 `ok: false` |
| `rlm.harness.dream_due()` | `(是否到期, 原因)`，读 journal 的 `next_at` |
| `rlm.harness.search(query)` | 搜索包含页；「没有可搜索词」的查询（ASCII < 3 字符、非 CJK 单字、只有标点）**报错**而不是静默返回空 |
| `rlm.harness.overview()` | memory 段显示为 `page-backed` 计数与 hook |

**页目录跟着 state 走**：`HarnessState(<x>/harness/harness_state.json)` 的页在 `<x>/memory/pages`。所以临时目录里的 state 天然隔离，不会写进真实 `~/.prime/agent`。`in_memory=True` 的 state 没有页库，写 memory 直接抛 `RuntimeError`。

refine 的 `memory` 编辑在**全局作用域**下同样写页（`planner::apply_refinement_proposal` 带 `pages_dir`），local 作用域不写，避免会话内改动跨会话存储。

### 3b. 从旧条目迁移

`harness_state.json` 里已有的 `entries.memory` 是一笔要还的旧账：

1. `load()` 时若页库为空且条目里有 memory，把每条写成页（`type` 取条目的 `metadata.type`，缺省 `experience`；`hook` 取标题）。
2. 写页前先把 state 文件复制成 `harness_state.pre-pages.json`；**备份失败就不迁移**。
3. 迁移成功后写 `<agent dir>/memory/.legacy-imported`（含条数与时间）。
4. `save()` 只在标记存在时才停止写这个 kind；否则把文件里原有的 memory 条目**原样写回**，绝不静默丢弃。

## 4. 提示词

- `core.md`：记忆是页，digest 是索引，正文要读；写页时保留 frontmatter，结论放正文第一句。
- `REFINEMENT_SYSTEM_PROMPT`：refine 对记忆做**优化**（提炼 / 关联 / 抽象）；压缩、合并、晋升、删除属于定时的 dream pass；证据要写可解析的引用。

## 5. dream pass

页规则只有一个实现，在 kernel Python（`prime-agent-runtime/src/rlm/harness.py`）；Rust `pa-core::memory::dream` 提供宿主侧的可复现部分（到期判定、任务书、锁与 journal）。`prime-agent memory <op>` 是 kernel `rlm.harness.cli_dispatch` 的薄壳，两侧不会分叉。

| 位置 | 函数 | 作用 |
|---|---|---|
| Rust `memory::dream` | `dream_due(agent_dir, now)` | journal + 页库决定是否该跑；返回种子（draft 优先、其次无证据、再次最久未更新） |
| Rust | `clamp_next_at(now, requested)` | 下一次运行夹紧在 6 小时 ~ 14 天 |
| Rust | `heartbeat_interval(next_at, now)` | 把选择的时间转成 `every Nh` |
| Rust | `acquire_lock` / `release_lock` | 单 pass 锁，30 分钟视为陈旧 |
| Rust | `append_journal` / `read_journal` | JSONL：visited / compressed / merged / promoted / removed / next_at / why |
| Rust | `dream_prompt(decision)` | 子代理的任务书：允许的动作按优先级排列、抽取式压缩、删除的四条前置、同 pass 证据不能支持删除、预算 24 节点 / 3 轮 |
| Rust | `ensure_prompt_file(...)` | 把任务书写到 `<agent dir>/memory/DREAM.md` |
| kernel | `cli_dispatch` op=`plan` | **规则已能决定的动作**：`promote`（`_promotion_verdict` 判出的下一格，带 `to` / `why`）、`remove`（`_removal_refusal` 为 None 的页） |
| kernel | `_removal_refusal(slug, root)` | **唯一的删除判据**：plan 与执行都调它（正文 < 120 字符 ∧ 无证据 ∧ 不是任何 relations 端点（出入双向）∧ 非 disputed ∧ 最近写入 ≥ 14 天）。日期不可解析时 fail-closed |
| kernel | `merge_pages(keep, absorb, root)` | 由 pass 判定「两页同一结论」，代码只负责写：正文去重、证据带续行搬过去、所有 `target:` 改指存活页、被并页归档并记 `merged into <slug>`。同页 / 缺页 / `_entities` 拒绝 |
| kernel | `_promote_memory_page(slug, to, root)` | 按证据挣到的目标格换 type、把页移到 `<type>/`、删掉旧目录里的副本并记一行 `history`；`--to` 只是校验不是授权 |
| kernel | `_archive_memory_page` | 删除 = 归档 + 墓碑，不 unlink |

**边界**：`plan` 不含提炼 / 关联 / 抽象 / 合并——那四项需要 pass 的判断，代码只提供前置判定，避免"代码替模型拍板"。

## 6. dream 怎么被触发

**没有独立调度器。** 现有会话只在 daemon worker 存活时是 `active`，会话一停就 `archived`；绑在它上面的 cron job 会在第一次触发时被 `persisted_target_gone` 判定"目标已死"并整批取消。所以本分支不建"专用记忆会话"。

做法是**搭在活着的会话上**：

1. 每轮渲染 digest 时，若 `memory::dream::dream_due()` 为真 → 把 pass 的任务书写到 `<agent dir>/memory/DREAM.md`，并在 digest 末尾加一行提示（约 40 tok）。
2. 会话读到提示后，派**一个** subagent，任务就是 `DREAM.md` 的内容。
3. pass 结束写 `memory/journal/dream.log.jsonl`（含 `next_at`），下一次 `dream_due` 会因 `next_at` 未到而不触发。

关闭方式：`settings.json` 里 `harness.dreamDueHint: false`（只关提示，不动页库）。

`memory::dream::plan_pass()` 会先给出**规则已能决定**的动作（晋升、删除候选），pass 只需处理需要判断的部分（提炼 / 关联 / 抽象 / 合并）。

## 6b. 图遍历（读页即走边）

索引只路由；走图靠 `rlm.harness.read_page(slug)`：

- 返回正文 + 出边（`derived_from` / `part_of` / `contradicts`，frontmatter 里读）+ 反链（全库扫边字段，谁指向这页）。
- 读一次记一次 `weight`/`last_read`（每进程每页一次），衰减梯子才有输入——与 search 命中同一条 `_record_page_read` 通路。
- digest 索引行带紧凑边标 `· links: N out / M in`：路由时能看出枢纽页和孤叶页；fingerprint 覆盖边字段，改边即刷新 digest。

## 7. 未实现 / 已知缺口

| 项 | 状态 |
|---|---|
| daemon 级调度（不依赖会话活着） | 未做，需要 cron store 的 agent 级分区（评审 F1–F5） |
| `compress` / `abstract` 的执行 | 只有提示词（需要 pass 的下判断） |
| 页的本地作用域 | 未做：只有全局一份页库，local 请求被明确拒绝 |
| 归因：`evidence` 的引用存在性校验 | 未做（只解析条数） |
| `weight` 参与删除判据 | 不做：删除闸门不含 weight，设计 §4.1 已按此收口并记录理由 |

已收口（批 2/批 3）：页写入走同目录临时文件 + rename 的原子写（`memory::write_atomically` / kernel `_write_text_atomically`）；`slug` 字符集校验（`memory::is_valid_slug` / kernel `_valid_slug`）；规则单实现——kernel 拥有页规则（晋升/删除/合并/记 pass），`prime-agent memory` CLI 是 `rlm.harness.cli_dispatch` 的薄壳，Rust 侧只保留读（索引、`dream_due`）与 refine 的 `write_page`。
