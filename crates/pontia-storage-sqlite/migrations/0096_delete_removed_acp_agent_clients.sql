DELETE FROM agent_clients
WHERE client_type = 'acp' AND client_key NOT IN ('antigravity', 'grok', 'kiro');
