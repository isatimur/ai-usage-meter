#ifndef AIUM_H
#define AIUM_H

#ifdef __cplusplus
extern "C" {
#endif

char *aium_refresh(const char *home);

char *aium_accounts(const char *home);

char *aium_add_account(const char *home, const char *tool, const char *name, const char *folder);

char *aium_remove_account(const char *home, const char *tool, const char *folder);

char *aium_summary(const char *range);

char *aium_sessions(const char *range, unsigned int limit);

char *aium_daily_note(void);
char *aium_budget(double spent, double budget);

char *aium_status(void);

char *aium_latest_version(void);

char *aium_update_for(const char *current, const char *latest);

char *aium_privacy(void);

char *aium_privacy_disable(int apply);

char *aium_limits(const char *claude_token, const char *codex_token, const char *codex_account);

char *aium_claude_capture(const char *home);

char *aium_openrouter_key_usage(const char *key);

void aium_free(char *s);

#ifdef __cplusplus
}
#endif

#endif
