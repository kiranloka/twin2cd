ALTER TABLE webhook_deliveries ADD COLUMN outcome TEXT NOT NULL DEFAULT 'unknown';
ALTER TABLE webhook_deliveries ADD COLUMN detail TEXT NOT NULL DEFAULT '';
