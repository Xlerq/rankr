//! Raw financial ratios from one snapshot, canceling the monetary units.

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use crate::model::Fundamentals;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FundamentalRatios {
    pub net_margin: Option<Decimal>,
    pub operating_margin: Option<Decimal>,
    pub equity_ratio: Option<Decimal>,
    pub debt_to_equity: Option<Decimal>,
    pub ocf_to_net_income: Option<Decimal>,
}

impl FundamentalRatios {
    pub(crate) fn values(&self) -> [Option<Decimal>; 5] {
        [
            self.net_margin,
            self.operating_margin,
            self.equity_ratio,
            self.debt_to_equity,
            self.ocf_to_net_income,
        ]
    }
}

const ARITHMETIC_ERROR: &str = "fundamental ratio calculation exceeds Decimal precision/range";

/// Calculate dimensionless ratios without annualization or currency conversion.
pub fn calculate(input: &Fundamentals) -> Result<FundamentalRatios> {
    let liabilities = match (input.long_term_liabilities, input.short_term_liabilities) {
        (Some(long_term), Some(short_term)) => {
            let total = long_term
                .checked_add(short_term)
                .context(ARITHMETIC_ERROR)?;
            Some(total)
        }
        _ => None,
    };

    Ok(FundamentalRatios {
        net_margin: divide(input.net_income_parent, input.revenue)?,
        operating_margin: divide(input.operating_profit, input.revenue)?,
        equity_ratio: divide(input.equity_parent, input.assets)?,
        debt_to_equity: divide(liabilities, input.equity_parent)?,
        ocf_to_net_income: divide(
            input.operating_cash_flow,
            input
                .net_income_parent
                .filter(|income| *income > Decimal::ZERO),
        )?,
    })
}

fn divide(numerator: Option<Decimal>, denominator: Option<Decimal>) -> Result<Option<Decimal>> {
    let (Some(numerator), Some(denominator)) = (numerator, denominator) else {
        return Ok(None);
    };
    if denominator.is_zero() {
        return Ok(None);
    }
    let ratio = numerator
        .checked_div(denominator)
        .context(ARITHMETIC_ERROR)?;
    Ok(Some(ratio))
}
