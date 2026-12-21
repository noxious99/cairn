<script lang="ts">
  // A note's shape while it loads: title, topics, a few lines of text.
</script>

<div class="skeleton" role="status" aria-label="Loading the note">
  <span class="line title"></span>
  <span class="chips"><span class="line chip"></span><span class="line chip"></span><span class="line chip short"></span></span>
  <span class="line" style:width="96%"></span>
  <span class="line" style:width="90%"></span>
  <span class="line" style:width="78%"></span>
  <span class="line" style:width="84%"></span>
</div>

<style>
  .skeleton {
    display: grid;
    gap: 0.75rem;
    padding: 1.5rem 0;
    max-width: 44rem;
  }
  .line {
    display: block;
    height: 0.8rem;
    border-radius: var(--radius);
    background: linear-gradient(90deg, var(--sunk) 0%, var(--rule) 50%, var(--sunk) 100%);
    background-size: 200% 100%;
    animation: shimmer 1.4s ease-in-out infinite;
  }
  .title {
    height: 2rem;
    width: 60%;
    margin-bottom: 0.25rem;
  }
  .chips {
    display: flex;
    gap: 0.5rem;
    margin-bottom: 0.5rem;
  }
  .chip {
    width: 4.5rem;
    height: 1.25rem;
    border-radius: 999px;
  }
  .chip.short {
    width: 3.5rem;
  }
  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -100% 0;
    }
  }
</style>
