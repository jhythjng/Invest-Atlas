use crate::domain::Section;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum CalculationError {
    #[error("입력값은 유한한 숫자여야 합니다 / Values must be finite")]
    NonFinite,
    #[error("현재 가격, 주식 수, 기간, 환율은 0보다 커야 합니다 / Positive input required")]
    NonPositive,
    #[error(
        "적자 또는 0 이익 기업에는 PER 평가를 적용할 수 없습니다 / PER requires positive earnings"
    )]
    Earnings,
    #[error("확률은 0~100%이며 합계는 100%여야 합니다 / Probabilities must total 100%")]
    Probability,
    #[error("음수 배당·목표 가격 또는 유효하지 않은 가중치 / Invalid input range")]
    Range,
}
type Result<T> = std::result::Result<T, CalculationError>;
fn finite(xs: &[f64]) -> Result<()> {
    if xs.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(CalculationError::NonFinite)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Valuation {
    pub market_cap: f64,
    pub target_price: f64,
    pub upside: f64,
    pub annual_return: f64,
    pub margin: f64,
    pub implied_profit: f64,
}
pub fn per(
    profit: f64,
    multiple: f64,
    shares: f64,
    current: f64,
    years: f64,
    dividends: f64,
    dilution: f64,
) -> Result<Valuation> {
    finite(&[
        profit, multiple, shares, current, years, dividends, dilution,
    ])?;
    if profit <= 0. {
        return Err(CalculationError::Earnings);
    }
    if [multiple, shares, current, years].iter().any(|v| *v <= 0.) {
        return Err(CalculationError::NonPositive);
    }
    if dividends < 0. || dilution < 0. {
        return Err(CalculationError::Range);
    }
    let market_cap = profit * multiple;
    let target_price = market_cap / (shares * (1. + dilution));
    let annual_return = ((target_price + dividends) / current).powf(1. / years) - 1.;
    let result = Valuation {
        market_cap,
        target_price,
        upside: (target_price + dividends) / current - 1.,
        annual_return,
        margin: 1. - current / target_price,
        implied_profit: current * shares * (1. + dilution) / multiple,
    };
    finite(&[
        result.market_cap,
        result.target_price,
        result.upside,
        result.annual_return,
        result.margin,
        result.implied_profit,
    ])?;
    Ok(result)
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    pub probability: f64,
    pub target: f64,
    pub dividend: f64,
}
pub fn scenarios(rows: &[Scenario], current: f64) -> Result<(f64, f64)> {
    finite(&[current])?;
    if current <= 0. {
        return Err(CalculationError::NonPositive);
    }
    let mut sum = 0.;
    let mut expected = 0.;
    let mut loss = 0.;
    for r in rows {
        finite(&[r.probability, r.target, r.dividend])?;
        if !(0.0..=100.).contains(&r.probability) {
            return Err(CalculationError::Probability);
        }
        if r.target < 0. || r.dividend < 0. {
            return Err(CalculationError::Range);
        }
        sum += r.probability;
        let ret = (r.target + r.dividend) / current - 1.;
        expected += r.probability / 100. * ret;
        if ret < 0. {
            loss += r.probability / 100.;
        }
    }
    if (sum - 100.).abs() > 1e-7 {
        return Err(CalculationError::Probability);
    }
    finite(&[expected, loss])?;
    Ok((expected, loss))
}
pub fn score(sections: &[Section]) -> Result<(Option<f64>, f64)> {
    let mut total = 0.;
    let mut covered = 0.;
    let mut sum = 0.;
    for s in sections {
        finite(&[s.weight])?;
        if s.weight < 0. {
            return Err(CalculationError::Range);
        }
        total += s.weight;
        if let Some(v) = s.score {
            finite(&[v])?;
            if !(0.0..=10.).contains(&v) {
                return Err(CalculationError::Range);
            }
            covered += s.weight;
            sum += v * s.weight;
        }
    }
    if total <= 0. {
        return Ok((None, 0.));
    }
    if covered <= 0. {
        Ok((None, 0.))
    } else {
        Ok((Some(sum / covered * 10.), covered / total))
    }
}
pub fn convert(value: f64, unit: f64, fx: f64) -> Result<f64> {
    finite(&[value, unit, fx])?;
    if unit <= 0. || fx <= 0. {
        return Err(CalculationError::NonPositive);
    }
    let v = value * unit * fx;
    finite(&[v])?;
    Ok(v)
}
pub fn stress(value: f64, weight: f64, decline: f64) -> Result<f64> {
    finite(&[value, weight, decline])?;
    if value < 0. || !(0.0..=1.).contains(&weight) || !(0.0..=1.).contains(&decline) {
        return Err(CalculationError::Range);
    }
    let v = value * weight * decline;
    finite(&[v])?;
    Ok(v)
}
