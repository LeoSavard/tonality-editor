<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
How to get a film stock into Tonalité (module `film`): the short version of docs/STOCKS.md, for the person in front
of an edit that names a stock this install doesn't have. -->
<section class="grid gap-4 text-sm text-fg-2">
	<p>A film stock in Tonalité is a small file: what the film's maker publishes about it, read into numbers. Tonalité ships none, so each install has the stocks someone imported. An edit made with a stock needs that stock's file to be shown.</p>
	<div>
		<h2 class="text-sm font-medium text-fg">If someone has the file</h2>
		<p class="mt-1">Ask whoever made the edit for the stock's file (in their Tonalité: Black and white → Stock → <em>Export the file</em>). Then, in the editor, choose <em>Import its file…</em> on the grey panel, or Black and white → Stock → <em>Import a stock file…</em>.</p>
	</div>
	<div>
		<h2 class="text-sm font-medium text-fg">Making one from the datasheet</h2>
		<ol class="mt-1 grid list-decimal gap-1 pl-5">
			<li>Get the film's technical datasheet from its maker (a PDF).</li>
			<li>Read two graphs off it into numbers: the <strong>spectral sensitivity</strong> (sampled every 10 nm from 380 to 730 nm) and the <strong>characteristic curve</strong> (density against log exposure, as points), with the developer and time it was made with.</li>
			<li>Write them into a stock file. The format, field by field, and how to read a graph, are in Tonalité's documentation on stocks (STOCKS.md, with its source); its stock scripts do it for two kinds of sheet.</li>
			<li>Check it with <code>tonality-dev stock check &lt;file&gt;</code>, then import it.</li>
		</ol>
	</div>
	<div>
		<h2 class="text-sm font-medium text-fg">When a file is refused</h2>
		<p class="mt-1">Tonalité never fills in what a sheet doesn't show. If the sheet's graph stops before 730 nm, or its curve doesn't show the shadows down to the film's fog or the highlights up to white, the file is refused, saying which part and which range. Then the sheet doesn't support the stock, and the edit can go on without it.</p>
	</div>
</section>
