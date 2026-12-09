import 'package:app/api_client.dart';
import 'package:app/dashboard/dashboard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shows the workflows without an add button', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Inbox triage'), findsOneWidget);
    expect(find.text('Version 2'), findsOneWidget);
    expect(find.text('Active'), findsOneWidget);
    expect(find.byType(FloatingActionButton), findsNothing);
  });

  testWidgets('shows an empty state when no workflows exist', (tester) async {
    await tester.pumpWidget(
      MaterialApp(home: DashboardPage(loadWorkflows: () async => [])),
    );
    await tester.pumpAndSettle();

    expect(find.text('No workflows yet.'), findsOneWidget);
  });
}
