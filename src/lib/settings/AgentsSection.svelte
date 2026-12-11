<!-- The Settings page's Agents section: Idle shutdown and its limit.
     State: src/lib/idle/idleShutdown.svelte.ts. -->
<script lang="ts">
  import { idleShutdown, setIdleDays, toggleIdleShutdown } from "../idle/idleShutdown.svelte";
  import { daysText, IDLE_DAYS } from "../idle/model";
</script>

<section>
  <div class="section-header">
    <div>
      <h2>Agents</h2>
      <p class="hint">What happens to coding agents left running in Tabs.</p>
    </div>
  </div>
  <ul class="rows">
    <li class="row">
      <label class="check">
        <span class="label">
          Idle shutdown
          <span class="detail">
            Shuts down an agent that has had no action for {daysText(idleShutdown.days)}: nothing typed into
            it, no turn run, no question answered. Its Tab and shell stay, and Manager's feed says how to
            resume it. On this Mac's Tabs only; a Host does the same for its own (sidebar-termd's
            --idle-days).
          </span>
        </span>
        <input type="checkbox" checked={idleShutdown.on} onchange={() => void toggleIdleShutdown()} />
      </label>
    </li>
    <li class="row">
      <label class="check">
        <span class="label">
          Idle limit
          <span class="detail">How long an agent may sit without action before it is shut down.</span>
        </span>
        <select class="select" value={idleShutdown.days} onchange={(e) => void setIdleDays(Number(e.currentTarget.value))}>
          {#each IDLE_DAYS as days (days)}
            <option value={days}>{daysText(days)}</option>
          {/each}
        </select>
      </label>
    </li>
  </ul>
</section>
