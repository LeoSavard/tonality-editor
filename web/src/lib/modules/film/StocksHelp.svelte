<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
How to get a film stock into Tonalité (module `film`): the short version of docs/STOCKS.md, for the person in front
of an edit that names a stock this install doesn't have. -->
<section class="grid gap-4 text-sm text-fg-2">
	<div class="grid gap-1">
		<p>A film stock is a small file: its maker's datasheet, read into numbers.</p>
		<p>Tonalité ships none. An edit made with a stock needs that stock's file.</p>
	</div>
	<div>
		<h2 class="text-sm font-medium text-fg">If someone has the file</h2>
		<ol class="mt-1 grid list-decimal gap-1 pl-5">
			<li>Ask whoever made the edit for the stock's file.</li>
			<li>In their Tonalité: Black and white → Stock → <em>Export the file</em>.</li>
			<li>In the editor, choose <em>Import its file…</em> on the grey panel.</li>
			<li>Or: Black and white → Stock → <em>Import a stock file…</em>.</li>
		</ol>
	</div>
	<div>
		<h2 class="text-sm font-medium text-fg">Making one from the datasheet</h2>
		<ol class="mt-1 grid list-decimal gap-1 pl-5">
			<li>Get the film's technical datasheet from its maker (a PDF).</li>
			<li>Read its <strong>spectral sensitivity</strong> into numbers: every 10 nm, from 380 to 730 nm.</li>
			<li>Read its <strong>characteristic curve</strong>: density against log exposure, as points.</li>
			<li>Note the developer and time the curve was made with.</li>
			<li>Write them into a stock file. Tonalité's STOCKS.md gives the format, field by field.</li>
			<li>Its stock scripts do this for two kinds of sheet.</li>
			<li>Check it with <code>tonality-dev stock check &lt;file&gt;</code>, then import it.</li>
		</ol>
	</div>
	<div>
		<h2 class="text-sm font-medium text-fg">When a file is refused</h2>
		<div class="mt-1 grid gap-1">
			<p>Tonalité never fills in what a sheet doesn't show.</p>
			<p>A graph that stops before 730 nm is refused.</p>
			<p>So is a curve that misses the shadows down to fog, or the highlights up to white.</p>
			<p>The refusal says which part and range. The edit can go on without the stock.</p>
		</div>
	</div>
</section>
