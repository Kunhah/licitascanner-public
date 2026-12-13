//! Radar de licitações do PNCP: classificação por setor, pontuação de
//! viabilidade, histórico em SQLite e alertas no WhatsApp.

pub mod ai;
pub mod classify;
pub mod history;
pub mod pncp;
pub mod report;
pub mod scan;
pub mod score;
pub mod store;
pub mod suppliers;
pub mod text;
pub mod web;
pub mod whatsapp;
