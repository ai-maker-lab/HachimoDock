/* Included by the device runtime after form, save and writer roles are known. */
enum { MINIAPP_CRED_WRITE = 1, MINIAPP_CRED_READ, MINIAPP_CRED_ERASE };

static bool credential_key_repeated(const cJSON *first) {
  for (const cJSON *next = first->next; next; next = next->next)
    if (!strcmp(first->string, next->string)) return true;
  return false;
}

/* Keep editor controls, derived UI counters and VM outputs single-writer.
 * Text fields and their drafts are the editor's designated text data roles. */
static bool credential_var_available(const miniapp_runtime_t *r, int at) {
  if (at < 0 || runtime_host_variable(r,at)) return false;
  if (r->form.enabled) {
    if (at == r->form.focus_var || at == r->form.active_var) return false;
    for (unsigned f=0; f<r->form.count; f++)
      if (at == r->form.fields[f].var || at == r->form.fields[f].draft_var)
        return r->vars[at].type == MINIAPP_VAR_STRING;
  }
#if PET_FORM_V2_ENABLED
  if (r->form_text.enabled && (at == r->form_text.index_var || at == r->form_text.label_var)) return false;
#endif
#if PET_FORM_V3_ENABLED
  if (form3_owns(r,at)) {
    for (unsigned f=0; f<r->form3.count; f++)
      if (at == r->form3.fields[f].var || at == r->form3.fields[f].draft_var) return true;
    return false;
  }
#endif
#if PET_COMPONENT_PROGRAM_ENABLED
  if (r->program.enabled)
    for (unsigned i=0; i<8; i++) if (r->program.projection.target[i] == at) return false;
#endif
#if PET_P4_LONGTEXT
  for (unsigned i=0; i<r->surface.text_count; i++)
    if (r->surface.texts[i].used && !strcmp(r->surface.texts[i].count_var,r->vars[at].name)) return false;
#endif
  return true;
}

/* These handlers consume the action before ordinary transition dispatch. */
static bool credential_action_available(const miniapp_runtime_t *r, const char *action) {
  if (runtime_host_action(r,action) || r->local.enabled || r->side_enabled ||
      r->slicing || r->instrument || r->media || form_operation(r,action) >= 0) return false;
#if PET_P4_APP_SHELL
  if (pet_shell_tab_operation(action) != PET_SHELL_TAB_NONE) return false;
#endif
#if PET_COMPONENT_PROGRAM_ENABLED
  if (r->program.enabled)
    for (unsigned i=0; i<r->program.action_count; i++)
      if (!strcmp(r->program.actions[i].name,action)) return false;
#endif
  return true;
}

static bool compile_credential(miniapp_runtime_t *r, miniapp_transition_t *t, const cJSON *rule) {
  static const char *const fields[] = {"op", "slot", "result", "var"};
  const char *operation = json_string(rule, "op");
  int op;
  if (!strcmp(operation, "write")) op = MINIAPP_CRED_WRITE;
  else if (!strcmp(operation, "read")) op = MINIAPP_CRED_READ;
  else if (!strcmp(operation, "erase")) op = MINIAPP_CRED_ERASE;
  else return false;
  if (!pet_form_keys(rule, fields, op == MINIAPP_CRED_ERASE ? 3 : 4)) return false;
  int32_t slot;
  if (!pet_form_integer(cJSON_GetObjectItemCaseSensitive(rule, "slot"), &slot)
      || slot < 0 || slot >= PET_VAULT_SLOTS) return false;
  int result = find_var(r, json_string(rule, "result"));
  if (!credential_var_available(r,result) || r->vars[result].type != MINIAPP_VAR_INT
      || !credential_action_available(r,t->action)) return false;
  int max_result = 0;
  if (op != MINIAPP_CRED_ERASE) {
    int var = find_var(r,json_string(rule,"var"));
    if (!credential_var_available(r,var) || r->vars[var].type != MINIAPP_VAR_STRING) return false;
    t->credential_var = var;
    r->credential_vars |= UINT32_C(1) << var;
    if (op == MINIAPP_CRED_READ) max_result = runtime_string_limit(r,var);
  }
  if (r->vars[result].int_min > PET_VAULT_ERROR || r->vars[result].int_max < max_result) return false;
  t->credential_op = op;
  t->credential_slot = slot;
  t->credential_result = result;
  return true;
}

static bool credential_effects_valid(uint32_t mask, const miniapp_effect_t *effects, unsigned count) {
  for (unsigned i = 0; i < count; i++)
    if ((mask & (UINT32_C(1) << effects[i].var_index)) && effects[i].string_value[0]) return false;
  return true;
}

static bool parse_credentials(miniapp_runtime_t *r, const cJSON *root, char *error, size_t error_size) {
  const cJSON *item;
  unsigned i = 0;
  cJSON_ArrayForEach(item,cJSON_GetObjectItemCaseSensitive(root,"transitions")) {
    miniapp_transition_t *t = &r->transitions[i++];
    const cJSON *rule = cJSON_GetObjectItemCaseSensitive(item,"credential");
    if (!rule) continue;
    if (!cJSON_GetObjectItemCaseSensitive(root,"hachiCredentials")
        || cJSON_GetObjectItemCaseSensitive(root,"hachiWasm") || credential_key_repeated(rule)
        || !compile_credential(r,t,rule)) {
      set_error(error,error_size,"invalid declarative credential operation, slot, variable or result");
      return false;
    }
  }
  if (!r->credential_vars) return true;
  /* Editors automatically copy committed values to drafts and back. */
#if PET_FORM_V2_ENABLED
  for (unsigned f=0; r->form_text.enabled && f<r->form.count; f++) {
    uint32_t pair = (UINT32_C(1)<<r->form.fields[f].var) | (UINT32_C(1)<<r->form.fields[f].draft_var);
    if (pair & r->credential_vars) r->credential_vars |= pair;
  }
#endif
#if PET_FORM_V3_ENABLED
  for (unsigned f=0; r->form3.enabled && f<r->form3.count; f++) {
    uint32_t pair = (UINT32_C(1)<<r->form3.fields[f].var) | (UINT32_C(1)<<r->form3.fields[f].draft_var);
    if (pair & r->credential_vars) r->credential_vars |= pair;
  }
#endif
  if (r->credential_vars & r->save_vars) {
    set_error(error,error_size,"credential strings cannot be persisted as application variables");
    return false;
  }
  for (i=0; i<r->var_count; i++)
    if ((r->credential_vars & (UINT32_C(1)<<i)) && r->vars[i].string_value[0]) goto literal;
  for (i=0; i<r->transition_count; i++) {
    const miniapp_transition_t *t = &r->transitions[i];
    if (!credential_effects_valid(r->credential_vars,t->effects,t->effect_count+t->else_effect_count)) goto literal;
  }
  for (i=0; i<r->tick_count; i++) {
    const miniapp_tick_t *t = &r->ticks[i];
    if (!credential_effects_valid(r->credential_vars,t->effects,t->effect_count)
        || !credential_effects_valid(r->credential_vars,t->completion_effects,t->completion_effect_count)) goto literal;
  }
  return true;
literal:
  set_error(error,error_size,"credential strings must start empty and cannot be set from nonempty literals");
  return false;
}

/* The WASM API stores opaque bytes. Declarative strings require NUL-free UTF-8. */
static bool credential_text_valid(const unsigned char *s, size_t n) {
  while (n) {
    unsigned c = *s++;
    n--;
    if (!c) return false;
    if (c < 0x80) continue;
    unsigned tail = c < 0xe0 ? 1 : c < 0xf0 ? 2 : 3;
    if (c < 0xc2 || c > 0xf4 || tail > n) return false;
    if ((c == 0xe0 && *s < 0xa0) || (c == 0xed && *s >= 0xa0)
        || (c == 0xf0 && *s < 0x90) || (c == 0xf4 && *s >= 0x90)) return false;
    n -= tail;
    while (tail--) if ((*s++ & 0xc0) != 0x80) return false;
  }
  return true;
}

/* The model lock binds owner and buffers to the accepted component instance. */
static int apply_credential(miniapp_runtime_t *r, const miniapp_transition_t *t) {
  int status;
  if (t->credential_op == MINIAPP_CRED_ERASE) {
    status = pet_component_vault_erase(r->widget_id,t->credential_slot);
  } else {
    miniapp_var_t *var = &r->vars[t->credential_var];
    size_t limit = runtime_string_limit(r,t->credential_var);
    if (t->credential_op == MINIAPP_CRED_READ) {
      memset(var->string_value,0,sizeof(var->string_value));
      status = pet_component_vault_read(r->widget_id,t->credential_slot,var->string_value,limit);
      if (status >= 0 && ((size_t)status > limit
          || !credential_text_valid((const unsigned char *)var->string_value,status))) status = PET_VAULT_INVALID;
#if PET_FORM_V2_ENABLED
      if (status >= 0 && r->form_text.enabled &&
          !pet_form_utf8(var->string_value,limit,NULL,NULL,NULL)) status = PET_VAULT_INVALID;
#endif
#if PET_FORM_V3_ENABLED
      if (status >= 0 && form3_owns(r,t->credential_var) &&
          !pet_form_utf8(var->string_value,limit,NULL,NULL,NULL)) status = PET_VAULT_INVALID;
#endif
      if (status < 0) memset(var->string_value,0,sizeof(var->string_value));
    } else {
      size_t n = strnlen(var->string_value,sizeof(var->string_value));
      status = n && n <= limit && credential_text_valid((const unsigned char *)var->string_value,n)
        ? pet_component_vault_write(r->widget_id,t->credential_slot,var->string_value,n) : PET_VAULT_INVALID;
    }
  }
  return status;
}
