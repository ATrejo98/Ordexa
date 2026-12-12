-- Migration 0025: Agnostic Multisystem Architecture - Remove Default System Concept
-- Ensures no external system is hardcoded as default or privileged

UPDATE external_systems SET is_default = false WHERE is_default = true;
ALTER TABLE external_systems ALTER COLUMN is_default SET DEFAULT false;
