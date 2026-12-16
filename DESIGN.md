# Reader 桌面设计

Reader 桌面从零基于 `ely-nsh-base`（Orthographic Industrial 视觉系统）构建，采用平面正交工业语言：暖纸浅色与炭黑深色双模式、清晰的高对比细线与结构粗线、朱红强调色仅用于当前位置、焦点、主操作与危险确认，并加载 ELY 字体家族（Doto / Inter / ELY Mono）。所有界面颜色、间距、圆角、线宽与动效均来自 ELY tokens，除 PDF 纸张与选区高亮外不引入裸色值。

## 整体结构

- **顶部标签栏**：采用正交文件夹标签造型。左侧放置 `READER` 品牌识别点，紧接固定书架标签与可横向滚动的已打开书籍标签。当前标签以卡片底色升起，顶部附带朱红指示条，当前书籍的关闭按钮常显，与书名共享同一标签板；非当前标签的关闭按钮在悬停或键盘聚焦时显现。
- **命令工具栏**：以 ELY 图标与视觉规范封装的工具栏图标按钮（配 ELY 反色工具提示，支持选中态与自定义阅读图标）与 `ely_nsh_base::divider(Vertical)` 组织为导入、上下文操作（书架视图切换 / 阅读书签、翻页、进度读数、PDF 缩放与适应模式）、外观与设置三个分区。
- **书架视图**：
  - 空书架使用 `ely_nsh_base::empty_state` 十字准星脉冲标靶，提供主操作「导入文件…」、次操作「导入文件夹…」与快捷键提示（`ely_nsh_base::kbd`）。
  - 书架顶部以 `ely_nsh_base::heading(Section)` 展示藏书编号与延伸标尺线。
  - 卡片视图采用正交书籍图板：悬停时四角收拢朱红取景框；缺失封面时绘制带装订线、格式编号与图标的出版物占位板；底部以细线分隔格式徽章（`ely_nsh_base::badge`）、等宽年份与更多操作按钮，卡片支持右键菜单。
  - 列表视图采用可调列宽的二维表格：粗底线表头、等宽字段标题、悬停/拖动高亮的列宽手柄、行右键菜单与尾随菜单按钮。
- **阅读体验**：
  - 书签目录面板停靠于左侧，内部使用 `ely_nsh_base::table_of_contents(Rail)` 呈现带滑动朱红游标的层级目录，空目录显示行内 `EmptyState`。
  - 设置在书架上以 `nsh_base::sheet(Right)` 配合 ELY 抽屉头部样式与半透明深色遮罩从右侧滑入（避免 ELY 默认抽屉遮罩在深浅色下完全不透明），在阅读中停靠于右侧便于实时预览排版。全部控件均使用 ELY 组件：`Heading(Section)` 分区、`Switch` 切换深浅外观、`Select` 选择 EPUB 字体、`NumberField(Stepper)` 调节字号/行距/段距/宽度/缩放比例、`SegmentedControl` 切换 PDF 适应模式、`Button` 与 `StatusDot` 处理翻译缓存清除。
  - 选区翻译浮层在释放点附近弹出高对比反色 `Button` 触发器，悬停时变为朱红，结果面板采用 ELY 仪器面板样式，加载态使用 `Spinner(Bars)`，错误态使用 `Callout(Warning)` 与重试按钮，就绪态支持滚动选文与复制译文。
  - 重命名使用 `ely_nsh_base::dialog` + 支持自动聚焦的 ELY 样式输入框（含焦点指示点与空输入校验抖动）；删除使用 `ely_nsh_base::alert_dialog(Danger)`（含斜线底纹与危险条纹动画）。
- **状态提示与底栏**：瞬时导入/错误通知以 `ely_nsh_base::banner`（信息/警告双态）展示并可关闭；窗口底部常驻 `ely_nsh_base::status_bar`，实时反馈书库/阅读状态与可点击读数（读数变化时底线闪烁）。

## 动效清单

| 状态变化 | 使用工具与 Token | 减少动态效果 |
| --- | --- | --- |
| 按钮、图标按钮、开关、列表行悬停与按下 | `ely_nsh_base::motion::state_transition`（`FAST` 80ms / `OUT`），颜色与边框过渡 | 时长为 0，直接切换 |
| 标签激活与关闭按钮显隐 | 顶部朱红指示条 `ScaleX` 展开（`BASE` 160ms / `OUT`）；非当前标签的关闭按钮随 `group_hover` / `focus_visible` 过渡 | 直接显示/隐藏 |
| 书架书籍卡片悬停 | 四角朱红取景框从 8pt 外收拢并淡入（`AnimatedValue`，`BASE` 160ms / `OUT`） | 不位移，直接显示边框态 |
| 空书架标靶与加载指示 | `EmptyState` 准星脉冲与 `Spinner` 循环帧动画（`PULSE` 1200ms） | 静止停驻 |
| 区块标题标尺与分隔线挂载 | `Heading` / `Divider` 标尺从左或中点绘制（`SLOW` 240ms / `EMPHASIS` 480ms / `OUT`） | 直接完整显示 |
| 目录当前章节切换 | `TableOfContents` 左侧朱红游标平移并缩放高度（`BASE` 160ms / `OUT`） | 直接定位 |
| 设置项切换（开关、下拉、分段、输入框） | `Switch` 滑块平移（`BASE`）；`Select` 箭头旋转 180° 与弹层淡入（`BASE`）；`SegmentedControl` 选中滑块平移缩放（`BASE`）；`TextField` / `NumberField` 焦点圆点缩放（`FAST`）与非法输入横向抖动（`SLOW`） | 全部直接切换，无抖动 |
| 抽屉、对话框与通知横幅 | 书架设置 `Drawer` 右侧滑入；`Dialog` / `AlertDialog` 淡入与危险条纹滑入（`BASE` / `SLOW`）；`Banner` 顶部落入与警告条纹循环；`StatusBar` 新消息上浮与读数底线闪烁（`BASE` / `SLOW` / `HOLD`） | 直接出现/更新，条纹静止 |
| 正文滚动、列宽拖动与选区 | 滚轮平滑滚动，触摸板与列宽手柄 1:1 跟手 | 取消惯性与过渡，1:1 跟随 |
