pub mod analytics;
pub mod app;
pub mod backup;
mod broker_reports;
mod broker_reports_save;
mod broker_reports_view;
pub mod database;
pub mod decision_compass;
mod decision_compass_view;
mod decision_diagram;
pub mod decision_engine;
mod decision_finance;
mod decision_list;
pub mod decision_process;
mod decision_routes;
mod decision_stages;
mod decision_wizard;
mod decision_workspace;
pub mod deletion;
pub mod document_viewer;
pub mod domain;
mod feeds;
#[cfg(test)]
mod feeds_bench;
mod feeds_link;
mod feeds_topics;
mod feeds_view;
mod font_settings;
pub mod fonts;
pub mod hub;
pub mod integrations;
mod kind_catalog;
mod knowledge_links;
mod letters;
mod letters_view;
mod market_dashboard;
mod market_history;
pub mod market_outlook;
mod market_pulse;
mod market_pulse_view;
mod market_watchlist;
mod md_board;
mod md_reader;
mod portfolio_overview;
mod public_data;
mod questionnaire_editor;
mod quotes;
pub mod review_compare;
mod settings;
mod stock_category;
mod stock_form;
mod stock_suggest;
pub mod telegram;
pub mod theme;
pub mod ui;
#[cfg(feature = "ui-audit")]
pub mod ui_audit;
#[cfg(not(feature = "ui-audit"))]
#[path = "ui_audit_stub.rs"]
pub mod ui_audit;
mod watch_search;

mod reading_tools;
mod report_fullscreen;
mod report_revisions;
pub mod research_view;
pub mod tracking;
pub mod workspace;
pub mod writing;

pub mod library;

pub mod collections;
mod research_context;
mod research_desk;
mod research_library;
mod stock_comment;
mod stock_reports;
mod workspace_tabs;

mod import_material;
mod improvement_notes;
mod improvement_notes_view;
pub mod intelligence;
mod page_kit;
mod stock_news;
mod stock_news_view;
mod themes;
mod themes_view;
