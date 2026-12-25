use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Text,
    Definitions,
    Context,
}

impl Query {
    pub(super) fn namespace(self) -> u8 {
        match self {
            Self::Text => 1,
            Self::Definitions => 2,
            Self::Context => 3,
        }
    }

    pub(super) fn prompt(self, source: &str) -> String {
        let instruction = match self {
            Self::Text => "请将以下文本翻译为简体中文，直接输出翻译结果，不要进行任何解释。",
            Self::Definitions => {
                "请将以下英语单词翻译成简体中文，用英汉词典的写法列出常用的不同词义。按常用程度排列，不要重复近义词。只输出一行，用分号隔开，最多五项，不写英文、例句或解释。"
            }
            Self::Context => {
                "请将以下英语原句翻译为简体中文。保留 <w> 和 </w> 标签，只在标签内写出所标单词在本句中的一个准确译法，不要将相邻词语或否定词放入标签。只输出带标签的译文。"
            }
        };
        format!("{instruction}\n\n{source}")
    }

    pub(super) fn result(self, content: &str) -> Option<Arc<str>> {
        match self {
            Self::Text => Some(content.into()),
            Self::Definitions => {
                let mut senses = Vec::new();
                for sense in content.split([';', '；', '\n']).map(str::trim) {
                    if !sense.is_empty() && !senses.contains(&sense) {
                        if sense.chars().count() > 32
                            || sense.contains(['<', '>', '。', '！', '？'])
                        {
                            return None;
                        }
                        senses.push(sense);
                        if senses.len() == 5 {
                            break;
                        }
                    }
                }
                (!senses.is_empty()).then(|| senses.join("；").into())
            }
            Self::Context => {
                let (_, after) = content.split_once("<w>")?;
                let (word, tail) = after.split_once("</w>")?;
                let word = word.trim();
                if word.is_empty()
                    || word.chars().count() > 32
                    || word.contains(['<', '>', '\n', '。', '；', ';'])
                    || tail.contains("<w>")
                {
                    return None;
                }
                Some(word.into())
            }
        }
    }
}
