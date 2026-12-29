//! KITE 11 binary operators. Only explicit trait contracts opt a class in.
use crate::types::{Method, ParamMode, Token, TypeKind, Visibility};

struct Protocol {
    pub contract: &'static str,
    pub method: &'static str,
    tokens: &'static [Token],
}

use Token::{Equal, Greater, GreaterEqual, Less, LessEqual, Minus, NotEqual, Plus, Slash, Star};
const OPERATORS: &[Protocol] = &[
    Protocol {
        contract: "Сложение",
        method: "сложить",
        tokens: &[Plus],
    },
    Protocol {
        contract: "Вычитание",
        method: "вычесть",
        tokens: &[Minus],
    },
    Protocol {
        contract: "Умножение",
        method: "умножить",
        tokens: &[Star],
    },
    Protocol {
        contract: "Деление",
        method: "разделить",
        tokens: &[Slash],
    },
    Protocol {
        contract: "Сравнение",
        method: "сравнить",
        tokens: &[Equal, NotEqual, Less, LessEqual, Greater, GreaterEqual],
    },
];

#[derive(Clone)]
pub struct Operator {
    pub method: &'static str,
    tokens: &'static [Token],
    pub input: TypeKind,
    pub output: TypeKind,
}

impl Operator {
    pub fn lookup(ops: &[Self], token: &Token) -> Option<Self> {
        ops.iter().find(|op| op.tokens.contains(token)).cloned()
    }
    pub fn comparison(&self) -> bool {
        self.tokens.len() > 1
    }
    pub(super) fn resolve(contract: &str, method: &Method) -> Result<Option<Self>, String> {
        let alg = &method.algorithm;
        let Some(op) = OPERATORS
            .iter()
            .find(|op| op.contract == contract && op.method == alg.name.as_ref())
        else {
            return Ok(None);
        };
        if method.visibility != Visibility::Public
            || alg.effects.is_async
            || !alg.type_params.is_empty()
            || !matches!(alg.params.as_slice(),[p] if p.mode==ParamMode::In && p.type_kind.is_some() && p.default.is_none())
            || alg.return_type.is_none()
        {
            return Err(format!(
                "Оператор '{contract}' требует открытый синхронный метод с одним входным параметром и результатом"
            ));
        }
        if op.tokens.len() > 1 && alg.return_type != Some(TypeKind::Int64) {
            return Err("Метод 'сравнить' типажа 'Сравнение' должен возвращать цел".into());
        }
        Ok(Some(Self {
            method: op.method,
            tokens: op.tokens,
            input: alg.params[0].type_kind.clone().unwrap(),
            output: alg.return_type.clone().unwrap(),
        }))
    }
}
