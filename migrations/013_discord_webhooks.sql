-- Configurable webhook event filters and Discord embed formatting with avatar support.
ALTER TABLE webhooks ADD COLUMN format TEXT NOT NULL DEFAULT 'standard' CHECK(format IN ('standard','discord'));
ALTER TABLE webhooks ADD COLUMN events TEXT NOT NULL DEFAULT '[]';
ALTER TABLE webhooks ADD COLUMN bot_name TEXT NOT NULL DEFAULT '';
ALTER TABLE webhooks ADD COLUMN avatar_url TEXT NOT NULL DEFAULT '';

DROP TRIGGER IF EXISTS hook_outbox;
CREATE TRIGGER hook_outbox AFTER INSERT ON events
WHEN new.entity IN ('ticket','inbox','document','discussion','comment','attachment','project','claim','milestone','handoff','progress') BEGIN
    INSERT INTO webhook_deliveries(webhook_id,event_id,next_at,created_at,updated_at)
      SELECT h.id,new.id,new.created_at,new.created_at,new.created_at FROM webhooks h
      WHERE h.project_id=new.project_id AND h.disabled_at IS NULL
      AND EXISTS(SELECT 1 FROM project_visibility v WHERE v.project_id=h.project_id AND v.user_id=h.created_by AND v.role IN ('owner','admin'))
      AND (
        h.events='[]'
        OR instr(h.events, '"' || (CASE
            WHEN new.entity='ticket' AND new.action='create_ticket' THEN 'ticket_created'
            WHEN new.entity='ticket' AND new.action IN ('complete_ticket','submit_work') THEN 'ticket_completed'
            WHEN new.entity='ticket' AND new.action IN ('update_ticket','transition_ticket','link_tickets','restore_ticket','archive_ticket') THEN 'ticket_updated'
            WHEN new.entity IN ('claim','ticket') AND new.action IN ('claim_ticket','release_ticket','renew_claim') THEN 'ticket_claimed'
            WHEN new.entity='comment' AND new.action IN ('add_comment','update_comment','created','edited') THEN 'ticket_commented'
            WHEN new.entity IN ('ticket','progress','handoff') AND new.action IN ('report_progress','report_blocker','save_handoff') THEN 'ticket_reported'
            WHEN new.entity IN ('project','milestone') THEN 'project_updated'
            ELSE 'other'
        END) || '"') > 0
      );
END;
