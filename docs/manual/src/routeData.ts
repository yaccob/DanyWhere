// The home page is a landing page without the chapters beside it
// (`template: splash`). In the app, whose manual has a window of its own, it
// is the first thing to read: there the chapters stand beside it as beside
// every other page. The website keeps its landing page. Named in
// astro.config.mjs for the app's build only.
import { defineRouteMiddleware } from "@astrojs/starlight/route-data";

export const onRequest = defineRouteMiddleware((context) => {
  context.locals.starlightRoute.hasSidebar = true;
});
