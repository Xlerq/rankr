use std::sync::OnceLock;

use crate::model::DailyCandle;

/// Yahoo supplied flat, zero-volume placeholders for these PZU sessions.
/// OHLC was checked against BiznesRadar and Stock Analysis. For 9 December,
/// the cross-check was the valid Yahoo candle. Adjusted close and volume come
/// from Stock Analysis. All rows are in PLN and follow the September dividend.
pub(crate) fn verified_pzu_candles() -> &'static [DailyCandle] {
    static REPAIRS: OnceLock<Vec<DailyCandle>> = OnceLock::new();
    REPAIRS.get_or_init(|| {
        csv::Reader::from_reader(include_bytes!("../../data/raw/pzu_price_repairs.csv").as_slice())
            .deserialize()
            .map(|row| row.expect("valid verified PZU candle"))
            .collect()
    })
}
