//! Fetching, pure parsing, and JSON persistence are independent modules.
//! The rankr program refreshes these data sources before starting its local page.

pub mod archive;
mod bank_collect;
mod bank_fundamentals;
mod charts;
mod company_archive;
pub mod data_collect;
pub mod data_refresh;
pub mod fundamental_points;
pub mod fundamental_points_table;
pub mod fundamental_ratios;
pub mod fundamental_table;
pub mod history;
mod http;
pub mod model;
pub mod page;
pub mod parser;
pub mod ranking;
mod scorecard;
mod seasonality;
pub mod sentiment;
pub mod shorts;
pub mod shorts_collect;
pub mod source;
pub mod storage;
pub mod technical;
pub mod technical_table;
mod weekly_shorts;
mod yahoo;
