<script setup lang="ts">
import { useRouter } from "vue-router";
// Old pinned tabs and bookmarks now enter the project workspace.
void useRouter().replace({ name: "studio" });
</script>
<template><div /></template>
